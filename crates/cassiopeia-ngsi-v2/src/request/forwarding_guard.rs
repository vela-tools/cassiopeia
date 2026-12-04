/// How a read keeps to the broker's own entities, decided once per read and carried by every
/// entities request of it, so no request of one read can differ from the others in it.
///
/// A broker forwards a query it is not told to keep to itself to the context providers registered
/// with it, and filters and orders none of what they answer (Orion's manual, Orion 4.7.0, "Context
/// Providers registration and request forwarding").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForwardingGuard {
    /// Every request sends `options=skipForwarding`, which keeps it to the broker's own entities.
    SkipForwarding,
    /// No request sends `options`: the broker does not know `skipForwarding`, which Orion has since
    /// 3.1.0, and was found to hold no registration, so it has nothing to forward a query to.
    NoRegistrations,
}
