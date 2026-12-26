"""Acquire the exact catalog-selected Admin release in a new private directory."""
from hashlib import sha256
import json
from pathlib import Path
import sys
import tarfile
from urllib.parse import quote
from urllib.request import urlopen

CATALOG = Path(__file__).resolve().parents[2] / 'services/@serviceadmin/service.json'
PIN = ('service-lasso/lasso-serviceadmin', '2026.12.10-5af1452',
       '@serviceadmin-linux.tar.gz', '5f26655d31966a78e15cbad87d08a4964cdeb8c1c11e5cf433fc189bc0c82227')


def require(condition):
    if not condition:
        raise ValueError("unverified catalog Admin")


def acquire(destination):
    manifest = json.loads(CATALOG.read_bytes())
    source = manifest['artifact']['source']
    linux = manifest['artifact']['platforms']['linux']
    identity = (source['repo'], source['tag'], linux['assetName'])
    require(identity == PIN[:3] and manifest['id'] == '@serviceadmin')
    require(source['type'] == 'github-release' and linux['archiveType'] == 'tar.gz')
    require(linux['command'] == 'node' and linux['args'] == ['runtime/server.js'])
    require(linux['checksum'] == {'algorithm': 'sha256', 'assetName': 'SHA256SUMS.txt'})
    require(destination.is_absolute())
    destination.mkdir(mode=0o700)
    endpoint = f'https://github.com/{source["repo"]}/releases/download/{quote(source["tag"], safe="")}/'

    def download(name, limit):
        with urlopen(endpoint + quote(name, safe=''), timeout=60) as response:
            require(response.url.startswith('https://'))
            data = response.read(limit + 1)
            require(0 < len(data) <= limit)
            return data

    index = download(linux['checksum']['assetName'], 1048576).decode().splitlines()
    name = linux['assetName']
    matches = [line.split()[0] for line in index
               if len(line.split()) == 2 and line.split()[1].lstrip('*') == name]
    require(matches == [PIN[3]])
    data = download(name, 128 * 1024 * 1024)
    require(sha256(data).hexdigest() == PIN[3])
    archive = destination / name
    archive.write_bytes(data)
    total = 0
    seen = set()
    with tarfile.open(archive, 'r:gz') as package:
        for member in package:
            path = Path(member.name)
            require(not path.is_absolute() and '..' not in path.parts)
            require(member.isdir() or member.isfile())
            require(path not in seen and len(seen) < 20000)
            seen.add(path)
            total += member.size
            require(total <= 512 * 1024 * 1024)
            if path.parts:
                package.extract(member, destination, filter='data')
    for item in ['dist/index.html', 'runtime/server.js']:
        require((destination / item).is_file())
    print(json.dumps(dict(repo=identity[0], tag=identity[1], asset=name, sha256=PIN[3])))


if __name__ == '__main__':
    acquire(Path(sys.argv[1]))
