"""Authentication attribution controls for the retained terminal relay."""
import unittest
from windows_retained_terminal import request_credentials


class Credentials(unittest.TestCase):
    def test_exact_single_credential(self):
        token = "generated-token"
        for headers in ({"Authorization": "Bearer " + token}, {"X-Service-Lasso-Admin-Token": token}):
            allowed, forwarded = request_credentials(headers, token)
            self.assertTrue(allowed)
            self.assertEqual(forwarded, headers)
        for headers in ({}, {"Authorization": "Bearer wrong"}, {"X-Service-Lasso-Admin-Token": "wrong"},
                        {"Authorization": "Bearer " + token, "X-Service-Lasso-Admin-Token": token}):
            allowed, _ = request_credentials(headers, token)
            self.assertFalse(allowed)


if __name__ == "__main__": unittest.main()
