//! One bounded read-only transaction. Initializers always run again after
//! reopening the collection. Only an explicit session may reuse the ACK.
use super::*;

const INVALID: &str = "动态参数只能引用前序回复，不能修改报告 ID、命令字或重复写入同一位置";
const CHECKSUM: &str = "动态校验必须覆盖所有参数并匹配查询模板";

impl Layout {
    pub(in crate::hid::custom) fn session_polls(&self) -> Option<u16> {
        self.query.as_ref()?.session_polls
    }
    pub(in crate::hid::custom) fn stream_at(&self, i: usize) -> Option<flow::Stream> {
        if i == 0 {
            self.query.as_ref()?.stream
        } else {
            self.reports.get(i - 1)?.query.as_ref()?.stream
        }
    }
    pub(super) fn check_dependencies(&self) -> Result<()> {
        let plan = self.plan(ReportMode::Input);
        let extended = plan.iter().any(|r| {
            r.query.is_some_and(|q| {
                q.initialize
                    || q.join
                    || !q.parameters.is_empty()
                    || q.checksum.is_some()
                    || q.branch.is_some()
                    || q.session_polls.is_some()
                    || q.stream.is_some()
                    || q.sequence.is_some()
            })
        });
        if !extended {
            return Ok(());
        }
        for (i, r) in plan.iter().enumerate() {
            let q = r.query.ok_or("动态查询的每一步均需配置查询命令")?;
            if q.session_polls
                .is_some_and(|n| !q.initialize || !(2..=1024).contains(&n))
            {
                return Err("会话轮数须为 2 至 1024 且只能配置在初始化握手上".into());
            }
            if q.sequence.is_some() && q.checksum.is_some() {
                return Err(CHECKSUM.into());
            }
            if let Some(s) = q.stream
                && (q.join
                    || !s.valid(r.prefix.len(), r.length as usize)
                    || plan.iter().filter(|p| p.query == Some(q)).count() != 1)
            {
                return Err("动态分段需要独立的 Input 查询和有效的序号、长度及结束标记".into());
            }
            let start = plan.iter().position(|v| v.query == Some(q)).unwrap();
            if q.initialize
                && (i != 0
                    || plan.len() < 2
                    || !q.parameters.is_empty()
                    || q.join
                    || q.sequence.is_some()
                    || q.stream.is_some()
                    || q.branch.is_some())
            {
                return Err("初始化握手必须是第一条独立查询且仅有一份回复".into());
            }
            if q.join && plan.iter().filter(|v| v.query == Some(q)).count() < 2 {
                return Err("分段合并至少需要两份可区分的回复".into());
            }
            let source_len = |slot: usize| {
                plan[slot]
                    .query
                    .and_then(|q| q.stream)
                    .map_or(plan[slot].length as usize, |s| s.min_length)
            };
            let checksum = q.checksum.or(q.sequence.and_then(|s| s.checksum));
            if let Some(b) = &q.branch
                && (b.report >= start
                    || b.offset == 0
                    || b.offset >= source_len(b.report)
                    || b.mask == 0
                    || b.equals & !b.mask != 0
                    || b.otherwise.len() != q.bytes.len()
                    || b.otherwise.first() != q.bytes.first()
                    || !q
                        .bytes
                        .iter()
                        .zip(&b.otherwise)
                        .enumerate()
                        .skip(1)
                        .any(|(at, (a, b))| {
                            a != b
                                && !q.parameters.iter().any(|p| p.offset == at)
                                && checksum.is_none_or(|c| c.offset != at)
                                && q.sequence.is_none_or(|s| s.offset != at)
                        })
                    || checksum.is_some_and(|c| {
                        c.calculate(&b.otherwise) != b.otherwise.get(c.offset).copied()
                    })
                    || q.sequence
                        .is_some_and(|s| q.bytes.get(s.offset) != b.otherwise.get(s.offset)))
            {
                return Err("条件分支须读取前序回复，备选查询需保留报告 ID、长度和序号起点，并至少改变一个固定命令字节".into());
            }
            if q.parameters.len() > 8 {
                return Err(INVALID.into());
            }
            for (index, p) in q.parameters.iter().enumerate() {
                if p.report >= start
                    || p.from == 0
                    || p.from >= source_len(p.report)
                    || q.sequence
                        .is_some_and(|s| s.offset == p.offset || Some(s.echo) == p.echo)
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
            if let Some(c) = checksum
                && ((q.parameters.is_empty() && q.sequence.is_none())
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
            if let Some(b) = &q.branch {
                slots.push(b.report)
            }
            slots.extend(q.parameters.iter().map(|p| p.report));
        }
        slots
    }

    pub(in crate::hid::custom) fn verify_echoes(&self, packets: &[impl AsRef<[u8]>]) -> Result<()> {
        let plan = self.plan(ReportMode::Input);
        for (i, (r, packet)) in plan.iter().zip(packets).enumerate() {
            // Offline replay has no outgoing counter. Replies to the same
            // command still have to agree, including across a counter wrap.
            if let Some(s) = r.query.and_then(|q| q.sequence)
                && plan[..i].iter().zip(packets).any(|(prior, frame)| {
                    prior.query == r.query
                        && frame.as_ref().get(s.echo) != packet.as_ref().get(s.echo)
                })
            {
                return Err(MISMATCH.into());
            }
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
