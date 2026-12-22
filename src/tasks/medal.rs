//! 粉丝勋章的筛选、点亮与点赞分批计划。纯函数，便于穷举边界。

use std::collections::HashSet;

use crate::bilibili::model::LiveMedalItem;
use crate::error::{AppError, AppResult};

/// 每次调用 `likeReportV3` 上报的最大点赞数（与网页端节奏一致）。
pub const LIKE_BATCH_SIZE: u32 = 50;

/// 解析黑白名单的主播 UID（逗号/空格/换行分隔，均为正整数）。
pub fn parse_uid_filter(raw: &str) -> AppResult<HashSet<u64>> {
    let mut set = HashSet::new();
    for part in raw.split([',', '，', ' ', '\n', '\r', ';', '；']) {
        let token = part.trim();
        if token.is_empty() {
            continue;
        }
        let uid: u64 = token
            .parse()
            .map_err(|_| AppError::BadRequest(format!("存在非法 UID：`{token}`")))?;
        if uid == 0 {
            return Err(AppError::BadRequest("UID 不能为 0".into()));
        }
        set.insert(uid);
    }
    Ok(set)
}

/// 按白名单 / 黑名单与等级阈值筛选需要执行每日任务的粉丝牌。
///
/// 规则：
/// 1. 若 `skip_level > 0`，跳过 `level >= skip_level` 的粉丝牌；
/// 2. 若 `whitelist` 非空，只保留 `target_id` 在白名单里的粉丝牌（黑名单失效）；
/// 3. 否则跳过 `target_id` 在 `blacklist` 里的粉丝牌。
pub fn filter_medals(
    items: &[LiveMedalItem],
    whitelist: &HashSet<u64>,
    blacklist: &HashSet<u64>,
    skip_level: u32,
) -> Vec<LiveMedalItem> {
    let min_skip = i64::from(skip_level);
    items
        .iter()
        .filter(|m| {
            if min_skip > 0 && m.level >= min_skip {
                return false;
            }
            if !whitelist.is_empty() {
                whitelist.contains(&m.target_id)
            } else {
                !blacklist.contains(&m.target_id)
            }
        })
        .cloned()
        .collect()
}

/// 把单直播间点赞总数拆成每批不超过 [`LIKE_BATCH_SIZE`] 的序列（总和 capped 到上限）。
pub fn like_batches(total: u32) -> Vec<u32> {
    let mut remaining = total.min(crate::config::MAX_LIVE_LIKE_COUNT);
    let mut out = Vec::new();
    while remaining > 0 {
        let step = remaining.min(LIKE_BATCH_SIZE);
        out.push(step);
        remaining -= step;
    }
    out
}

/// 从勋章列表里挑出**需要点亮**的勋章 id。
///
/// 规则：
/// * 只处理未点亮的（`is_lighted == 0`）；
/// * 今日亲密度已满的牌子不用再点亮；
/// * 按 `medal_id` 升序全部点亮（不再有数量上限）。
pub fn medals_to_light(items: &[LiveMedalItem]) -> Vec<u64> {
    let mut ids: Vec<u64> = items
        .iter()
        .filter(|m| !m.lit() && m.medal_id > 0 && !m.today_full())
        .map(|m| m.medal_id)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// 统计用：已点亮数量。
pub fn lit_count(items: &[LiveMedalItem]) -> usize {
    items.iter().filter(|m| m.lit()).count()
}

/// 挑出今日亲密度未满的粉丝牌（用于弹幕 / 点赞）。
pub fn medals_needing_intimacy(items: &[LiveMedalItem]) -> Vec<LiveMedalItem> {
    items.iter().filter(|m| !m.today_full()).cloned().collect()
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
        assert_eq!(medals_to_light(&items), vec![2]);
    }

    #[test]
    fn lights_all_sorted() {
        let items = vec![
            medal(3, false, 0, 1500),
            medal(1, false, 0, 1500),
            medal(2, false, 0, 1500),
        ];
        assert_eq!(medals_to_light(&items), vec![1, 2, 3]);
    }

    #[test]
    fn skips_full_today_and_zero_id() {
        let items = vec![
            medal(0, false, 0, 1500),
            medal(5, false, 1500, 1500),
            medal(6, false, 0, 0),
        ];
        // id=0 是异常数据；亲密度已满的跳过；day_limit=0 视为无上限，仍要点亮
        assert_eq!(medals_to_light(&items), vec![6]);
    }

    #[test]
    fn dedups_and_sorts() {
        let items = vec![
            medal(9, false, 0, 1500),
            medal(9, false, 0, 1500),
            medal(4, false, 0, 1500),
        ];
        assert_eq!(medals_to_light(&items), vec![4, 9]);
    }

    #[test]
    fn empty_input() {
        assert!(medals_to_light(&[]).is_empty());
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

    #[test]
    fn intimacy_filter_skips_full_and_keeps_lit() {
        let items = vec![
            medal(1, true, 0, 1500),
            medal(2, true, 1500, 1500),
            medal(3, false, 0, 1500),
            medal(4, false, 10, 0),
        ];
        let kept: Vec<u64> = medals_needing_intimacy(&items)
            .iter()
            .map(|m| m.medal_id)
            .collect();
        assert_eq!(kept, vec![1, 3, 4]);
    }

    #[test]
    fn filter_respects_whitelist_blacklist_and_level() {
        let mut m1 = medal(1, false, 0, 1500);
        m1.target_id = 101;
        m1.level = 10;
        let mut m2 = medal(2, false, 0, 1500);
        m2.target_id = 102;
        m2.level = 21;
        let mut m3 = medal(3, false, 0, 1500);
        m3.target_id = 103;
        m3.level = 15;
        let all = vec![m1, m2, m3];

        // 跳过 >= 21 级 + 黑名单 103 → 只剩 101
        let empty = HashSet::new();
        let black = parse_uid_filter("103").expect("black");
        let kept = filter_medals(&all, &empty, &black, 21);
        assert_eq!(
            kept.iter().map(|m| m.target_id).collect::<Vec<_>>(),
            vec![101]
        );

        // 白名单生效时黑名单被忽略
        let white = parse_uid_filter("103").expect("white");
        let kept = filter_medals(&all, &white, &black, 21);
        assert_eq!(
            kept.iter().map(|m| m.target_id).collect::<Vec<_>>(),
            vec![103]
        );
    }

    #[test]
    fn like_batches_splits_and_caps_at_1000() {
        assert_eq!(like_batches(0), Vec::<u32>::new());
        assert_eq!(like_batches(30), vec![30]);
        assert_eq!(like_batches(120), vec![50, 50, 20]);
        let capped = like_batches(2000);
        assert_eq!(capped.iter().sum::<u32>(), 1000);
        assert!(capped.iter().all(|&b| b <= LIKE_BATCH_SIZE));
    }
}
