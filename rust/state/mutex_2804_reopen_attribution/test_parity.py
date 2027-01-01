import unittest
from pathlib import Path


class ParityTests(unittest.TestCase):
    def test_only_reopen_observation_changes(self):
        tests = Path(__file__).resolve().parents[1] / 'tests'
        original = (tests / 'windows_mutex_2804_child_diagnostic.rs').read_text()
        actual = (tests / 'windows_mutex_2804_reopen_diagnostic.rs').read_text()
        forward = '''                for category in ["success", "error-5", "error-6", "error-32", "error-87", "other"] {
                    if value == &format!("MUTEX_REOPEN={category}") { println!("\\nMUTEX_REOPEN={category}"); }
                }
'''
        self.assertEqual(actual.count(forward), 1)
        actual = actual.replace(forward, '')
        old = '''    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let file = unsafe { File::from_raw_handle(handle) };'''
        new = '''    if handle == INVALID_HANDLE_VALUE {
        let error = io::Error::last_os_error();
        if std::env::var("LASSO_2804_ROLE").as_deref() == Ok("independent") {
            let category = match error.raw_os_error() {
                Some(5) => "error-5", Some(6) => "error-6", Some(32) => "error-32",
                Some(87) => "error-87", _ => "other",
            };
            println!("\\nMUTEX_REOPEN={category}");
        }
        return Err(error);
    }
    if std::env::var("LASSO_2804_ROLE").as_deref() == Ok("independent") { println!("\\nMUTEX_REOPEN=success"); }
    let file = unsafe { File::from_raw_handle(handle) };'''
        self.assertEqual(actual.count(new), 1)
        self.assertEqual(actual.replace(new, old), original)


if __name__ == '__main__': unittest.main()
