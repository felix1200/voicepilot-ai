                .trim_start_matches("请")
                .trim_start_matches("把")
                .trim();
            let after = spoken[index + marker.len()..].trim();
            let candidate = if !before.is_empty() { before } else { after };
            let candidate = candidate
                .trim_start_matches("当前")
                .trim_end_matches("窗口")
                .trim();
            let target = if candidate.is_empty() || candidate == "当前" { None } else { Some(candidate) };
            return window_inspection::manage_window(action, target);
        }

        if let Some((query, control_type)) = spoken_control_click_target(spoken) {
            let process_id = window_inspection::foreground_process_id()
                .ok_or_else(|| "无法确认当前活动窗口，请先切换到目标应用。".to_string())?;
            let outcome = ui_automation::click_named_control(process_id, query, control_type)?;
            return Ok(outcome);
        }

        if (lower.contains("查找") && (lower.contains("控件") || lower.contains("按钮")))
            || lower.contains("找一下") || lower.contains("找按钮")
        {
            let query = ["查找控件", "查找按钮", "找按钮", "找一下", "查找"]
                .iter()
                .find_map(|marker| spoken.find(marker).map(|index| spoken[index + marker.len()..].trim()))
                .unwrap_or("")
                .trim_matches(|character: char| character == '：' || character == ':' || character == ' ' || character == '，' || character == ',');
            let query = query
                .strip_prefix("名称为")
                .or_else(|| query.strip_prefix("名字叫"))
                .unwrap_or(query)
                .trim();
            let query = query.strip_suffix("按钮").or_else(|| query.strip_suffix("控件")).unwrap_or(query).trim();
            if query.is_empty() {
                return Err("请说出要查找的控件名称，例如：查找保存按钮。".into());
            }
            let process_id = window_inspection::foreground_process_id()