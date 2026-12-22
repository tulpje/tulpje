pub trait Task {
    fn name() -> &'static str;

    fn unique() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // impl so we can easily use strings for testing
    impl Task for String {
        fn name() -> &'static str {
            "string"
        }
    }
}
