#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Bitboard(pub u128);

impl Bitboard {
    pub const BOARD_MASK: u128 = (1u128 << 81) - 1;

    #[inline(always)]
    pub fn from_sq(sq: u8) -> Self {
        assert!(sq < 81);
        Self(1u128 << sq)
    }

    #[inline(always)]
    pub fn is_empty(self) -> bool {
        (self.0 & Self::BOARD_MASK) == 0
    }

    #[inline(always)]
    pub fn pop_lsb(&mut self) -> Option<u8> {
        let masked = self.0 & Self::BOARD_MASK;
        if masked == 0 {
            return None;
        }
        let sq = masked.trailing_zeros() as u8;
        self.0 &= self.0 - 1;
        Some(sq)
    }
}
