//! 投币数量计算。这是本项目最需要“先查后做、不重复、不浪费”的逻辑，
//! 所以单独成模块并配齐边界测试。

pub use crate::config::MAX_DAILY_COINS;

/// 每日投币经验上限（10 经验/枚）。
pub const DAILY_COIN_EXP_CAP: i64 = 50;
/// 每投 1 枚硬币获得的经验。
pub const EXP_PER_COIN: i64 = 10;
/// 单个视频最多投 2 枚（B 站规则）；每日 5 枚需要分散到多个视频。
pub const MAX_COINS_PER_VIDEO: u8 = 2;

/// 一次投币计划：把「今日已投」「经验缺口」「用户每日上限」「保留余额」分开算清楚。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoinPlan {
    pub today_exp: i64,
    /// 今日已经投出的枚数（由今日投币经验折算）。
    pub already: u8,
    /// 拿满今日经验还差的枚数。
    pub needed: u8,
    /// 用户每日上限扣除今日已投后的剩余额度。
    pub remaining_cap: u8,
    /// 余额扣除保留数后最多还能花的枚数。
    pub spendable: u64,
    /// 本次实际应投枚数 = 三者取最小。
    pub to_send: u8,
}

/// 根据「今日已得投币经验」「当前硬币余额」「需要保留的硬币数」「每日最多投币数」计算计划。
///
/// * `already = 今日经验 / 10`，每日上限要扣掉今天已经投过的部分；
/// * `needed` 只保证拿满今日经验，不会多投；
/// * `remaining_cap = min(daily_max, 5) - already`，`daily_max` 是每日累计上限；
/// * `spendable = floor(max(balance, 0)) - keep`，不足 1 枚时返回 0；
/// * `to_send = min(needed, remaining_cap, spendable)`。
pub fn plan_coins(today_exp: i64, balance: f64, keep: u32, daily_max: u32) -> CoinPlan {
    let gained = today_exp.clamp(0, DAILY_COIN_EXP_CAP);
    let already = (gained / EXP_PER_COIN).min(i64::from(MAX_DAILY_COINS)) as u8;
    let needed = ((DAILY_COIN_EXP_CAP - gained + EXP_PER_COIN - 1) / EXP_PER_COIN) as u8;
    let cap = daily_max.min(MAX_DAILY_COINS) as u8;
    let remaining_cap = cap.saturating_sub(already);
    let spendable = (balance.max(0.0).floor() as u64).saturating_sub(u64::from(keep));
    let to_send = needed
        .min(remaining_cap)
        .min(spendable.min(u64::from(u8::MAX)) as u8);
    CoinPlan {
        today_exp: gained,
        already,
        needed,
        remaining_cap,
        spendable,
        to_send,
    }
}

/// 把一次运行需要的总枚数切成每次最多 2 枚的批次（每批必须换不同视频）。
pub fn batch_sizes(total: u8) -> Vec<u8> {
    let mut left = total;
    let mut out = Vec::new();
    while left > 0 {
        let batch = left.min(MAX_COINS_PER_VIDEO);
        out.push(batch);
        left -= batch;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_gain_needs_five() {
        let plan = plan_coins(0, 100.0, 1, 5);
        assert_eq!(plan.already, 0);
        assert_eq!(plan.needed, 5);
        assert_eq!(plan.remaining_cap, 5);
        assert_eq!(plan.spendable, 99);
        assert_eq!(plan.to_send, 5);
    }

    #[test]
    fn daily_cap_is_an_upper_bound_not_a_target() {
        assert_eq!(plan_coins(0, 100.0, 1, 3).to_send, 3);
        assert_eq!(plan_coins(0, 100.0, 1, 0).to_send, 0);
        // 设 5 枚但经验只差 2 枚时，只投 2 枚（上限不是必须投满的目标）
        assert_eq!(plan_coins(30, 100.0, 1, 5).to_send, 2);
        // 防御性 clamp：即使配置异常也不超过 5 枚
        assert_eq!(plan_coins(0, 100.0, 1, 9).to_send, 5);
        assert_eq!(plan_coins(0, 100.0, 1, 9).remaining_cap, 5);
    }

    #[test]
    fn already_coined_reduces_remaining_cap() {
        let plan = plan_coins(30, 100.0, 1, 5);
        assert_eq!(plan.already, 3);
        assert_eq!(plan.needed, 2);
        assert_eq!(plan.remaining_cap, 2);
        assert_eq!(plan.to_send, 2);

        let at_cap = plan_coins(30, 100.0, 1, 3);
        assert_eq!(at_cap.already, 3);
        assert_eq!(at_cap.remaining_cap, 0);
        assert_eq!(at_cap.to_send, 0);

        let one_left = plan_coins(30, 100.0, 1, 4);
        assert_eq!(one_left.remaining_cap, 1);
        assert_eq!(one_left.to_send, 1);
    }

    #[test]
    fn partial_gain_rounds_up() {
        assert_eq!(plan_coins(10, 100.0, 1, 5).to_send, 4);
        assert_eq!(plan_coins(45, 100.0, 1, 5).to_send, 1);
        assert_eq!(plan_coins(49, 100.0, 0, 5).to_send, 1);
    }

    #[test]
    fn never_send_when_done() {
        assert_eq!(plan_coins(50, 100.0, 1, 5).to_send, 0);
        assert_eq!(plan_coins(60, 100.0, 1, 5).to_send, 0);
    }

    #[test]
    fn respects_balance_and_keep() {
        let plan = plan_coins(0, 3.0, 1, 5);
        assert_eq!(plan.spendable, 2);
        assert_eq!(plan.to_send, 2);
        assert_eq!(plan_coins(0, 1.0, 1, 5).to_send, 0);
        assert_eq!(plan_coins(0, 0.0, 0, 5).to_send, 0);
        assert_eq!(plan_coins(0, -5.0, 0, 5).to_send, 0);
        assert_eq!(plan_coins(0, 100.0, 2, 5).to_send, 5);
    }

    #[test]
    fn abnormal_exp_treated_as_zero() {
        assert_eq!(plan_coins(-30, 100.0, 1, 5).to_send, 5);
    }

    #[test]
    fn batching() {
        assert_eq!(batch_sizes(0), Vec::<u8>::new());
        assert_eq!(batch_sizes(5), vec![2, 2, 1]);
        assert_eq!(batch_sizes(4), vec![2, 2]);
        assert_eq!(batch_sizes(3), vec![2, 1]);
        assert_eq!(batch_sizes(1), vec![1]);
    }
}
