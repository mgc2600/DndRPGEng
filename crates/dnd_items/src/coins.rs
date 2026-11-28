use serde::{Deserialize, Serialize};

use crate::error::InvError;

/// Coin pouch. Conversion rates follow the SRD: 1 gp = 10 sp = 100 cp, 1 ep = 5 sp, 1 pp = 10 gp.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Coins {
    pub cp: u32,
    pub sp: u32,
    pub ep: u32,
    pub gp: u32,
    pub pp: u32,
}

impl Coins {
    pub fn total_cp(&self) -> u32 {
        self.cp
            + self.sp * 10
            + self.ep * 50
            + self.gp * 100
            + self.pp * 1000
    }

    /// Convert a copper total into the largest denominations.
    pub fn from_cp(total: u32) -> Self {
        let mut remaining = total;
        let pp = remaining / 1000;
        remaining %= 1000;
        let gp = remaining / 100;
        remaining %= 100;
        let ep = remaining / 50;
        remaining %= 50;
        let sp = remaining / 10;
        remaining %= 10;
        let cp = remaining;
        Coins { cp, sp, ep, gp, pp }
    }

    pub fn add(&mut self, other: &Coins) {
        self.cp += other.cp;
        self.sp += other.sp;
        self.ep += other.ep;
        self.gp += other.gp;
        self.pp += other.pp;
    }

    /// Spend `cost_cp` copper pieces, making change automatically.
    /// Returns the new coin state or InsufficientFunds.
    pub fn spend(&mut self, cost_cp: u32) -> Result<(), InvError> {
        let total = self.total_cp();
        if total < cost_cp {
            return Err(InvError::InsufficientFunds);
        }
        *self = Coins::from_cp(total - cost_cp);
        Ok(())
    }
}
