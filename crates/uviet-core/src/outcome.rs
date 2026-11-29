#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// Final text inserted at the composition, replacing whatever marked
    /// text is still shown.
    CommitText(String),
    /// The full text to show as marked text; empty clears the marked range.
    SetComposition(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disposition {
    /// The composition used the key; the client must not see it.
    Consume,
    /// The key passes through to the client unchanged.
    Pass,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub edits: Vec<Edit>,
    pub disposition: Disposition,
}
