//! One bounded read-only transaction. Initializers always run again after
//! reopening the collection. Nothing is retained between polls.
use super::*;

const INVALID: &str = "动态参数只能引用前序回复，不能修改报告 ID、命令字或重复写入同一位置";
const CHECKSUM: &str = "动态校验必须覆盖所有参数并匹配查询模板";

impl Layout {
    pub(super) fn check_dependencies(&self) -> Result<()> {
        let plan = self.plan(ReportMode::Input);
        let extended = plan.iter().any(|r| {
            r.query.is_some_and(|q| {
                q.initialize || q.join || !q.parameters.is_empty() || q.checksum.is_some()
            })
        });
        if !extended {
            return Ok(());
        }
        for (i, r) in plan.iter().enumerate() {
            let q = r.query.ok_or("动态查询的每一步均需配置查询命令")?;
            if q.sequence.is_some() {
                return Err("递增序号不可与握手、回复参数或分段合并混用".into());
            }
            let start = plan.iter().position(|v| v.query == Some(q)).unwrap();
            if q.initialize && (i != 0 || plan.len() < 2 || !q.parameters.is_empty() || q.join) {
                return Err("初始化握手必须是第一条独立查询且仅有一份回复".into());
            }
            if q.join && plan.iter().filter(|v| v.query == Some(q)).count() < 2 {
                return Err("分段合并至少需要两份可区分的回复".into());
            }
            if q.parameters.len() > 8 {
                return Err(INVALID.into());
            }
            for (index, p) in q.parameters.iter().enumerate() {
                if p.report >= start
                    || p.from == 0
                    || p.from >= usize::from(plan[p.report].length)
                    || p.offset < 2
                    || p.offset >= q.bytes.len()
                    || p.echo
                        .is_some_and(|e| e.checked_sub(1).and_then(|x| r.mask.get(x)) != Some(&0))
                    || q.parameters[..index]
                        .iter()
                        .any(|v| v.offset == p.offset || (p.echo.is_some() && p.echo == v.echo))
                {
                    return Err(INVALID.into());
                }
            }
            if let Some(c) = q.checksum
                && (q.parameters.is_empty()
                    || c.offset >= q.bytes.len()
                    || q.parameters
                        .iter()
                        .any(|p| p.offset < c.start || p.offset >= c.offset)
                    || c.calculate(&q.bytes) != Some(q.bytes[c.offset]))
            {
                return Err(CHECKSUM.into());
            }
        }
        Ok(())
    }

    // Logical fields see the first packet intact, then each subsequent
    // payload without ID or prefix. Physical indices never change.
    pub(in crate::hid::custom) fn fragments(&self) -> Vec<(usize, usize, usize)> {
        let plan = self.plan(ReportMode::Input);
        plan.iter()
            .enumerate()
            .filter_map(|(i, r)| {
                if !r.query.is_some_and(|q| q.join) {
                    return None;
                }
                let dest = plan[..i].iter().position(|v| v.query == r.query)?;
                Some((dest, i, 1 + r.prefix.len()))
            })
            .collect()
    }

    pub(in crate::hid::custom) fn control_slots(&self) -> Vec<usize> {
        let mut slots = vec![];
        for q in self.plan(ReportMode::Input).iter().filter_map(|r| r.query) {
            if q.initialize {
                slots.push(0)
            }
            slots.extend(q.parameters.iter().map(|p| p.report));
        }
        slots
    }

    pub(in crate::hid::custom) fn verify_echoes(&self, packets: &[impl AsRef<[u8]>]) -> Result<()> {
        for (r, packet) in self.plan(ReportMode::Input).iter().zip(packets) {
            if let Some(q) = r.query
                && !q.parameters.is_empty()
            {
                let mut sent = q.bytes.clone();
                sequence::render(&mut sent, &q.parameters, q.checksum, packets).ok_or(MISMATCH)?;
                if !sequence::echoes(&q.parameters, &sent, packet.as_ref()) {
                    return Err(MISMATCH.into());
                }
            }
        }
        Ok(())
    }
}
