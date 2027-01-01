"""Proposed synthetic controls; do not execute until concrete review."""
import io
import tarfile
import unittest
import zipfile

import artifacts


def bundle(members):
    output = io.BytesIO()
    with tarfile.open(fileobj=output, mode='w:gz') as archive:
        for name, data in members:
            item = tarfile.TarInfo(name)
            item.size = len(data)
            archive.addfile(item, io.BytesIO(data))
    return output.getvalue()


class ArchiveControls(unittest.TestCase):
    def test_rejects_changed_or_duplicate_image(self):
        image = b'generated-image'
        pin = artifacts.digest(image)
        valid = bundle([('service-lasso', image)])
        self.assertEqual(artifacts.checked_archive(valid, artifacts.digest(valid), {'service-lasso': pin}), {'service-lasso': pin})
        with self.assertRaises(ValueError):
            artifacts.checked_archive(valid, artifacts.digest(valid), {'service-lasso': artifacts.digest(b'other')})
        duplicate = bundle([('service-lasso', image), ('other/service-lasso', image)])
        with self.assertRaises(ValueError):
            artifacts.checked_archive(duplicate, artifacts.digest(duplicate), {'service-lasso': pin})

    def test_requires_exact_artifact_and_archive(self):
        image = b'generated-image'
        inner = bundle([('service-lasso', image)])
        out = io.BytesIO()
        with zipfile.ZipFile(out, 'w') as archive:
            archive.writestr('candidate.tar.gz', inner)
        raw = out.getvalue()
        host = {'digest': 'sha256:' + artifacts.digest(raw), 'core': {
            'asset': 'candidate.tar.gz', 'archive': artifacts.digest(inner),
            'images': {'service-lasso': artifacts.digest(image)}}}
        self.assertEqual(artifacts.hosted_zip(raw, host), inner)
        host['digest'] = 'sha256:' + '0' * 64
        with self.assertRaises(ValueError):
            artifacts.hosted_zip(raw, host)


if __name__ == '__main__':
    unittest.main()
