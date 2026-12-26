/// Days that a returned book stays on the hold shelf.
pub const SHELF_DAYS: u32 = 7;

/// The member who can collect the book, `days` after its return.
pub fn next_member(waiting: &[String], days: u32) -> Option<&String> {
    waiting.get((days / SHELF_DAYS) as usize)
}
