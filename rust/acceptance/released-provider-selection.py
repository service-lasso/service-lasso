"""Actual Linux resolver proof; never acquires or launches a provider."""
import hashlib
import json
from pathlib import Path
import platform
import subprocess
import sys
import tempfile


def execute(binary):
    assert platform.system() == 'Linux' and platform.machine() == 'x86_64'
    assert binary.is_absolute()
    pin = hashlib.sha256(binary.read_bytes()).hexdigest()
    results = {}
    with tempfile.TemporaryDirectory(prefix='sl2267-release-selection-') as folder:
        for provider in ('@node', '@java', '@python'):
            root = Path(folder) / provider[1:]
            root.mkdir()
            (root / 'RELEASED-PROVIDER-FIXTURE').write_text('declared-provider-http-v1\n')
            reply = subprocess.run([binary, root, provider, binary, 'select-only'],
                                   check=True, capture_output=True, timeout=20)
            assert len(reply.stdout) <= 16384 and not reply.stderr
            value = json.loads(reply.stdout)
            assert sorted(p.name for p in root.iterdir()) == ['RELEASED-PROVIDER-FIXTURE']
            if provider == '@python':
                assert value == dict(hostUnsupported=True, noEffects=True)
            else:
                selected = value['selection']
                assert value['selectionOnly'] is True and value['noEffects'] is True
                assert selected['service_id'] == provider and selected['platform_key'] == 'linux'
                assert selected['host'] == dict(platform='linux', arch='x64')
                assert selected['command'] == './bin/' + provider[1:]
                manifest = json.loads((Path(__file__).resolve().parents[2] / 'services' /
                                       provider / 'service.json').read_bytes())
                assert selected['tag'] == manifest['artifact']['source']['tag']
                assert selected['asset_name'] == manifest['artifact']['platforms']['linux']['assetName']
            results[provider] = value
    assert hashlib.sha256(binary.read_bytes()).hexdigest() == pin
    return dict(ok=True, scope='declared-linux-provider-selection', binarySha256=pin,
                nativeResults=results, acquired=False, launched=False)


if __name__ == '__main__':
    assert len(sys.argv) == 2
    print(json.dumps(execute(Path(sys.argv[1]))))
