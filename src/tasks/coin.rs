//! 投币数量计算。这是本项目最需要“先查后做、不重复、不浪费”的逻辑，
//! 所以单独成模块并配齐边界测试。

/// 每日投币经验上限（10 经验/枚）。
pub const DAILY_COIN_EXP_CAP: i64 = 50;
/// 每投 1 枚硬币获得的经验。
pub const EXP_PER_COIN: i64 = 10;
/// 单个视频最多投 2 枚（B 站规则）；每日 5 枚需要分散到多个视频。
pub const MAX_COINS_PER_REQUEST: u8 = 2;

/// 根据「今日已得投币经验」「当前硬币余额」「需要保留的硬币数」计算本次应投数量。
///
/// * 只会投出拿满今日经验所需的枚数，不会多投；
/// * 余额扣掉 `keep` 之后不足 1 枚时返回 0（宁可不做，也不把硬币花光）；
/// * `today_exp` 为负或异常值时按 0 处理。
pub fn coins_to_send(today_exp: i64, balance: f64, keep: u32) -> u8 {
    let gained = today_exp.clamp(0, DAILY_COIN_EXP_CAP);
    let missing_exp = DAILY_COIN_EXP_CAP - gained;
    if missing_exp <= 0 {
        return 0;
    }
    let needed = ((missing_exp + EXP_PER_COIN - 1) / EXP_PER_COIN) as u8;
    let usable = (balance.max(0.0).floor() as u64).saturating_sub(u64::from(keep));
    needed.min(usable.min(u64::from(u8::MAX)) as u8)
}

/// 把一次运行需要的总枚数切成每次 ≤5 枚的批次。
pub fn batch_sizes(total: u8) -> Vec<u8> {
    let mut left = total;
    let mut out = Vec::new();
    while left > 0 {
        let batch = left.min(MAX_COINS_PER_REQUEST);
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
        assert_eq!(coins_to_send(0, 100.0, 1), 5);
    }

    #[test]
    fn partial_gain_rounds_up() {
        assert_eq!(coins_to_send(10, 100.0, 1), 4);
        assert_eq!(coins_to_send(45, 100.0, 1), 1);
        assert_eq!(coins_to_send(49, 100.0, 0), 1);
    }

    #[test]
    fn never_send_when_done() {
        assert_eq!(coins_to_send(50, 100.0, 1), 0);
        assert_eq!(coins_to_send(60, 100.0, 1), 0);
    }

    #[test]
    fn respects_balance_and_keep() {
        assert_eq!(coins_to_send(0, 3.0, 1), 2);
        assert_eq!(coins_to_send(0, 1.0, 1), 0);
        assert_eq!(coins_to_send(0, 0.0, 0), 0);
        assert_eq!(coins_to_send(0, -5.0, 0), 0);
        assert_eq!(coins_to_send(0, 100.0, 2), 5);
    }

    #[test]
    fn abnormal_exp_treated_as_zero() {
        assert_eq!(coins_to_send(-30, 100.0, 1), 5);
    }

    #[test]
    fn batching() {
        assert_eq!(batch_sizes(0), Vec::<u8>::new());
        assert_eq!(batch_sizes(5), vec![2, 2, 1]);
        assert_eq!(batch_sizes(4), vec![2, 2]);
        assert_eq!(batch_sizes(1), vec![1]);
    }
}
