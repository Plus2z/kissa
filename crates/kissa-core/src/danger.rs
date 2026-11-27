//! Danger rules matching dangerRules.ts exactly.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DangerRule {
    pub id: String,
    pub pattern: String,
    pub message: String,
}

pub fn get_danger_rules() -> Vec<DangerRule> {
    vec![
        DangerRule {
            id: "rm-rf-root".into(),
            pattern: r"\brm\s+[^|;&><]*-[a-zA-Z]*[rf][a-zA-Z]*[^|;&><]*\s+(/|~|\*(\s|$)|\$HOME)(\s|$)".into(),
            message: "递归删除根目录/家目录级别的文件,不可恢复".into(),
        },
        DangerRule {
            id: "rm-rf-glob".into(),
            pattern: r"\brm\s+[^|;&><]*-[a-zA-Z]*r[a-zA-Z]*f?[^|;&><]*\s+\S*/\*".into(),
            message: "递归删除目录下全部内容".into(),
        },
        DangerRule {
            id: "fork-bomb".into(),
            pattern: r":\(\)\s*\{\s*:\|:&?\s*\}\s*;?\s*:".into(),
            message: "fork 炸弹,会耗尽系统进程资源".into(),
        },
        DangerRule {
            id: "mkfs".into(),
            pattern: r"\b(mkfs(\.\w+)?|wipefs|blkdiscard)\b".into(),
            message: "格式化/擦除块设备,数据全部丢失".into(),
        },
        DangerRule {
            id: "dd-to-device".into(),
            pattern: r"\bdd\b[^|;&]*\bof=/dev/(sd|nvme|hd|vd|mmcblk)".into(),
            message: "dd 直接写入物理磁盘,会毁掉分区数据".into(),
        },
        DangerRule {
            id: "redirect-to-device".into(),
            pattern: r">\s*/dev/(sd|nvme|hd|vd|mmcblk)".into(),
            message: "输出重定向到物理磁盘设备".into(),
        },
        DangerRule {
            id: "chmod-777-root".into(),
            pattern: r"\bchmod\s+(-[a-zA-Z]*R[a-zA-Z]*\s+)+777\s+/(\s|$)".into(),
            message: "对根目录递归放开全部权限,破坏系统安全".into(),
        },
        DangerRule {
            id: "sql-drop".into(),
            pattern: r"(?i)\b(DROP\s+(TABLE|DATABASE|SCHEMA)|TRUNCATE\s+TABLE)\b".into(),
            message: "SQL 删除表/库,数据不可恢复".into(),
        },
        DangerRule {
            id: "git-push-force".into(),
            pattern: r"\bgit\s+push\b[^|;&]*(\s|=)(-f\b|--force\b)".into(),
            message: "强制推送会覆盖远端历史,他人的提交可能丢失".into(),
        },

    ]
}

struct CompiledRule {
    rule: DangerRule,
    regex: Regex,
}

static COMPILED_RULES: LazyLock<Vec<CompiledRule>> = LazyLock::new(|| {
    get_danger_rules()
        .into_iter()
        .map(|r| {
            let re = Regex::new(&r.pattern).expect("Valid danger rule regex");
            CompiledRule { rule: r, regex: re }
        })
        .collect()
});

pub fn match_danger(text: &str) -> Option<DangerRule> {
    for cr in COMPILED_RULES.iter() {
        if cr.regex.is_match(text) {
            return Some(cr.rule.clone());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_danger_rules() {
        assert!(match_danger("rm -rf /").is_some());
        assert!(match_danger("rm -rf /tmp/*").is_some());
        assert!(match_danger("git push origin main --force").is_some());
        assert!(match_danger("git push -f origin main").is_some());
        assert!(match_danger("ls -la /").is_none());
        assert!(match_danger("echo hello").is_none());

        let sql_lower = match_danger("drop table users");
        assert!(sql_lower.is_some());
        assert_eq!(sql_lower.unwrap().id, "sql-drop");
        assert!(match_danger("DROP DATABASE prod").is_some());
        assert!(match_danger("truncate table audit_logs").is_some());
        assert!(match_danger("Drop Schema public").is_some());
    }
}
