use serde_json::Value;

// Compare every layer with the former builtInCard("hover") output. A size
// or layer-name check alone would discard personal designs.
const STOCK: &str = include_str!("legacy-hover.json");

pub(super) fn upgrade(layouts: &mut String, hover_percent: bool) -> bool {
    if !layouts.contains("\"hover\"") {
        return false;
    }
    let Ok(mut data) = serde_json::from_str::<Value>(layouts) else {
        return false;
    };
    if data["version"] != 1 || !data["tray"].is_null() {
        return false;
    }
    let hover = &data["hover"];
    if hover["width"] != 344 || !matches!(hover["height"].as_u64(), Some(288 | 348)) {
        return false;
    }
    let Ok(stock) = serde_json::from_str::<Vec<Value>>(STOCK) else {
        return false;
    };
    let matches = stock.into_iter().any(|mut candidate| {
        if candidate["height"] != hover["height"] {
            return false;
        }
        if hover["items"][0]["pixel"] == true {
            candidate["items"][0]["pixel"] = true.into();
        }
        // Removing only the reading is also a valid user customization.
        // Treat its absence as stock only when the option hid it.
        if !hover_percent
            && let Some(items) = candidate["items"].as_array_mut()
            && items.len() == hover["items"].as_array().map_or(0, Vec::len) + 1
        {
            items.retain(|l| l["kind"] != "reading");
        }
        candidate == *hover
    });
    if !matches {
        return false;
    }
    let Some(fields) = data.as_object_mut() else {
        return false;
    };
    fields.remove("hover");
    *layouts = if fields.len() == 1 {
        String::new()
    } else {
        data.to_string()
    };
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn follows_new_defaults_only_for_exact_stock_popups() {
        let stock: Vec<Value> = serde_json::from_str(STOCK).unwrap();
        for mut popup in stock {
            let mut raw = json!({"version":1,"hover":popup}).to_string();
            assert!(upgrade(&mut raw, true));
            assert!(raw.is_empty());
            popup["items"][0]["pixel"] = true.into();
            popup["items"]
                .as_array_mut()
                .unwrap()
                .retain(|l| l["kind"] != "reading");
            let mut data = json!({"version":1,"hover":popup,"byDevice":{"a":{"hover":popup}}});
            let mut raw = data.to_string();
            let original = raw.clone();
            assert!(!upgrade(&mut raw, true));
            assert_eq!(raw, original);
            assert!(upgrade(&mut raw, false));
            assert!(!upgrade(&mut raw, false));
            data.as_object_mut().unwrap().remove("hover");
            assert_eq!(serde_json::from_str::<Value>(&raw).unwrap(), data);
            popup["items"][0]["x"] = 26.into();
            let mut changed = json!({"version":1,"hover":popup}).to_string();
            let saved = changed.clone();
            assert!(!upgrade(&mut changed, false));
            assert_eq!(changed, saved);
        }
    }
}
