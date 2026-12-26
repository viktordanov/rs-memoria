/// Days that a member keeps a book.
pub const LOAN_DAYS: u32 = 21;

/// Whether a member can renew a loan.
pub fn can_renew(renewals: u32, waiting: usize) -> bool {
    renewals == 0 && waiting == 0
}
