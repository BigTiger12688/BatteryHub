//! A small, display-only projection of the same snapshot as the native fallback.
//! Never serialize preferences, history, packet data, or devices on other pages.
use super::{Content, Geometry, Pulse, Row, paint::tab_color, translate};
use serde_json::{Value, json};

fn row(r: &Row) -> Value {
    json!({"key":r.key,"name":r.name,"icon":r.icon,"value":r.value,"subtitle":r.subtitle,
        "live":r.live,"charging":r.charging,"gauge":r.gauge,"severity":format!("{:?}",r.severity)})
}

impl Content {
    pub(crate) fn web_frame(
        &self,
        g: &Geometry,
        stage: &str,
        page: usize,
        pulse: Option<&Pulse>,
        preview: bool,
    ) -> Value {
        let page = page.min(g.pages - 1);
        let mut p = self.palette();
        let resting_tab = stage == "compact" && g.edge_tab;
        if resting_tab {
            p.paper = tab_color(p.light);
            p.accent = p.paper;
        }
        let sample = (preview && stage == "event")
            .then(|| self.preview_status())
            .flatten();
        let hero = pulse
            .or(sample.as_ref())
            .map(|p| &p.0)
            .or_else(|| self.featured.and_then(|i| self.rows.get(i)))
            .filter(|_| !resting_tab);
        let c = &self.config;
        let bounds = match stage {
            "expanded" => g.panel,
            "event" => g.peek,
            _ => g.compact,
        };
        let rows: Vec<_> = if stage == "expanded" {
            self.rows
                .iter()
                .skip(page * g.per_page)
                .take(g.per_page)
                .map(row)
                .collect()
        } else {
            vec![]
        };
        let t = |zh, en| translate(&self.locale, zh, en).to_owned();
        json!({
            "stage":stage,"edge":c.edge,"notch":g.notch,"tab":g.edge_tab,
            "width":bounds.w,"height":bounds.h,"opacity":c.opacity,"motion":self.motion,
            "light":p.light,"paper":p.paper,"ink":p.ink,"accent":p.accent,"locale":self.locale,
            "hero":hero.map(row),"rows":rows,"page":page,"pages":g.pages,"total":self.rows.len(),
            "welcome":if self.welcome && stage=="event"{t("欢迎使用 BatteryHub","Welcome to BatteryHub")}else{String::new()},
            "empty":if self.rows.is_empty(){&self.empty}else{&self.unavailable},
            "labels":{"overview":t("设备总览","Overview"),"settings":t("设置","Settings"),
                "previous":t("上一页","Previous"),"next":t("下一页","Next"),
                "collapse":t("收起","Collapse"),"expand":t("展开","Expand")}
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projection_keeps_empty_readings_unknown_and_limits_pages() {
        let m = batteryhub::monitor::Monitor::default();
        let mut c = Content::capture(&m, "zh-CN");
        let g = Geometry::fit(&c.config, 0, 96, 1920, 1080).unwrap();
        let f = c.web_frame(&g, "compact", 90, None, false);
        assert_eq!(f["page"], 0);
        assert!(f["hero"].is_null());
        assert_eq!(f["rows"], json!([]));
        c.welcome = true;
        assert_eq!(
            c.web_frame(&g, "event", 0, None, false)["welcome"],
            "欢迎使用 BatteryHub"
        );
        assert_eq!(c.web_frame(&g, "expanded", 0, None, false)["welcome"], "");
    }
}
