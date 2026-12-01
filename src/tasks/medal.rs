//! 粉丝勋章的“点亮计划”。纯函数，便于穷举边界。

use crate::bilibili::model::LiveMedalItem;

/// 从勋章列表里挑出**需要点亮**的勋章 id。
///
/// 规则：
/// * 只处理未点亮的（`is_lighted == 0`）；
/// * 今日亲密度已满的牌子不用再点亮；
/// * 按 `medal_id` 升序，最多取 `limit` 个（避免一次点亮几百个牌子）；
/// * `limit == 0` 表示全部。
pub fn medals_to_light(items: &[LiveMedalItem], limit: u32) -> Vec<u64> {
    let mut ids: Vec<u64> = items
        .iter()
        .filter(|m| !m.lit() && m.medal_id > 0 && !m.today_full())
        .map(|m| m.medal_id)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    if limit > 0 {
        ids.truncate(limit as usize);
    }
    ids
}

/// 统计用：已点亮数量。
pub fn lit_count(items: &[LiveMedalItem]) -> usize {
    items.iter().filter(|m| m.lit()).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn medal(id: u64, lit: bool, feed: i64, limit: i64) -> LiveMedalItem {
        LiveMedalItem {
            medal_id: id,
            is_lighted: i64::from(lit),
            today_feed: feed,
            day_limit: limit,
            medal_name: format!("牌子{id}"),
            ..Default::default()
        }
    }

    #[test]
    fn picks_only_unlit() {
        let items = vec![medal(1, true, 0, 1500), medal(2, false, 0, 1500)];
        assert_eq!(medals_to_light(&items, 0), vec![2]);
    }

    #[test]
    fn respects_limit() {
        let items = vec![
            medal(3, false, 0, 1500),
            medal(1, false, 0, 1500),
            medal(2, false, 0, 1500),
        ];
        assert_eq!(medals_to_light(&items, 2), vec![1, 2]);
        assert_eq!(medals_to_light(&items, 0), vec![1, 2, 3]);
    }

    #[test]
    fn skips_full_today_and_zero_id() {
        let items = vec![
            medal(0, false, 0, 1500),
            medal(5, false, 1500, 1500),
            medal(6, false, 0, 0),
        ];
        // id=0 是异常数据；亲密度已满的跳过；day_limit=0 视为无上限，仍要点亮
        assert_eq!(medals_to_light(&items, 0), vec![6]);
    }

    #[test]
    fn dedups_and_sorts() {
        let items = vec![
            medal(9, false, 0, 1500),
            medal(9, false, 0, 1500),
            medal(4, false, 0, 1500),
        ];
        assert_eq!(medals_to_light(&items, 0), vec![4, 9]);
    }

    #[test]
    fn empty_input() {
        assert!(medals_to_light(&[], 5).is_empty());
        assert_eq!(lit_count(&[]), 0);
    }

    #[test]
    fn counts_lit() {
        let items = vec![
            medal(1, true, 0, 0),
            medal(2, true, 0, 0),
            medal(3, false, 0, 0),
        ];
        assert_eq!(lit_count(&items), 2);
    }
}
