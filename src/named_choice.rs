/// A closed set of values the config file and command line refer to by name.
pub(crate) trait NamedChoice: Copy + 'static {
    const ALL: &'static [Self];

    fn name(self) -> &'static str;

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|choice| choice.name() == name)
    }

    /// The choice `offset` places after this one in [`Self::ALL`], wrapping at both ends.
    fn shifted_by(self, offset: isize) -> Self
    where
        Self: PartialEq,
    {
        let position = Self::ALL
            .iter()
            .position(|&choice| choice == self)
            .unwrap_or_default();
        let count = Self::ALL.len().cast_signed();
        let shifted = (position.cast_signed() + offset).rem_euclid(count);
        Self::ALL[shifted.cast_unsigned()]
    }
}
