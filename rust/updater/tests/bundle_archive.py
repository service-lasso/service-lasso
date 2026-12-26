"""Generated qualification of the actual product archive; no product trust input."""
import copy
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

if not __debug__ or len(sys.argv) != 6:
    raise SystemExit('assertions, verifier, archive, release, exact source and version required')
verifier, original, release_file = map(lambda p: Path(p).resolve(strict=True), sys.argv[1:4])
source, version = sys.argv[4:]
release = json.loads(release_file.read_text())
assert release['sourceCommit'] == source and release['version'] == version
archive = original.read_bytes()
root = Path(tempfile.mkdtemp(prefix='native-bundle-archive-'))
root.chmod(0o700)
count = 0
passed = False
env = {k: v for k, v in os.environ.items() if k in ['SystemRoot', 'SYSTEMROOT', 'TEMP', 'TMP']}
env['PATH'] = ''

def trial(data, identity=None, accepted=False, runtime_qualified=False):
    global count
    identity = copy.deepcopy(identity or release)
    identity['size'] = len(data)
    identity['sha256'] = hashlib.sha256(data).hexdigest()
    file = root / 'archive.tar.gz'
    file.write_bytes(data)
    offer = root / 'release.json'
    offer.write_text(json.dumps(identity))
    result = subprocess.run([verifier, offer, file, source, version], env=env, capture_output=True, timeout=20)
    assert (result.returncode == 0) == accepted, (count, result.stderr[:128])
    if accepted:
        receipt = json.loads(result.stdout)
        assert receipt['files'] == 6 and not receipt['productionAdmission'] and not receipt['installedEffectsVerified']
        assert receipt['runtimeQualified'] is runtime_qualified
    count += 1

def signed_tar(raw, identity=None):
    trial(gzip.compress(raw, compresslevel=1, mtime=0), identity)

def checksum(raw, position=0):
    raw[position+148:position+156] = b'        '
    raw[position+148:position+156] = f'{sum(raw[position:position+512]):06o}\0 '.encode()
    return raw

try:
    with tarfile.open(fileobj=io.BytesIO(archive),mode='r:gz') as original_tar:
        provenance=json.loads(original_tar.extractfile('core-provenance.json').read())
    trial(archive, accepted=True,runtime_qualified=provenance.get('artifactCustody')==dict(protocol=1,required=True))
    trial(archive+b'foreign')
    trial(archive+archive)
    trial(archive[:-1])
    raw = gzip.decompress(archive)
    positions = []
    offset = 0
    while raw[offset:offset+512].strip(b'\0'):
        size = int(raw[offset+124:offset+136].strip(b'\0 '), 8)
        positions.append((offset, size))
        offset += 512 + (size+511)//512*512
    assert len(positions) == 6
    for flag in [b'1', b'2', b'5', b'x', b'g', b'L']:
        changed = bytearray(raw)
        changed[156:157] = flag
        signed_tar(checksum(changed))
    changed = bytearray(raw)
    changed[:100] = b'../escape'+b'\0'*91
    signed_tar(checksum(changed))
    changed = bytearray(raw)
    changed[345:352] = b'prefix/'
    signed_tar(checksum(changed))
    second = positions[1][0]
    changed = bytearray(raw)
    changed[second:second+100] = changed[:100]
    signed_tar(checksum(changed, second))
    signed_tar(raw[positions[1][0]:])
    signed_tar(raw[:offset]+raw[:512]+bytes(1024))
    signed_tar(bytes(1024))
    changed = bytearray(raw)
    changed[-1] = 1
    signed_tar(changed)
    changed = bytearray(raw)
    changed[124:136] = b'77777777777\0'
    signed_tar(checksum(changed))
    changed = bytearray(raw)
    changed[148] ^= 1
    signed_tar(changed)
    changed = bytearray(raw)
    changed[100:108] = b'0000777\0'
    signed_tar(checksum(changed))
    for position, size in positions:
        if size % 512:
            changed = bytearray(raw)
            changed[position+512+size] = 1
            signed_tar(changed)
            break
    else:
        raise AssertionError('product needs padding refusal case')
    changed = bytearray(raw)
    changed[512] ^= 1
    signed_tar(changed)
    with tarfile.open(fileobj=io.BytesIO(archive), mode='r:gz') as tar:
        files = {m.name: tar.extractfile(m).read() for m in tar.getmembers()}
    def rebuilt(files, identity):
        stream = io.BytesIO()
        with tarfile.open(fileobj=stream, mode='w', format=tarfile.USTAR_FORMAT) as tar:
            for name, content in sorted(files.items()):
                member=tarfile.TarInfo(name)
                member.size=len(content)
                member.mode=0o755 if identity['files'][name]['executable'] else 0o644
                tar.addfile(member,io.BytesIO(content))
        return gzip.compress(stream.getvalue(),compresslevel=1,mtime=0)
    for filename, field, value in [('core-components.json','version','foreign'),('core-components.json','sourceRevision','b'*40),('core-components.json','host','foreign'),('core-provenance.json','version','foreign'),('core-provenance.json','productionAdmission',True),('core-provenance.json','languageRuntimes',['node'])]:
        changed=copy.deepcopy(files)
        content=json.loads(changed[filename]);content[field]=value
        changed[filename]=(json.dumps(content,separators=(',',':'))+'\n').encode()
        identity=copy.deepcopy(release)
        identity['files'][filename]['size']=len(changed[filename])
        identity['files'][filename]['sha256']=hashlib.sha256(changed[filename]).hexdigest()
        if filename=='core-components.json':
            identity['componentManifestSha256']=identity['files'][filename]['sha256']
        trial(rebuilt(changed,identity),identity)
    for custody,accepted in [({'protocol':1,'required':True},True),({'protocol':2,'required':True},False),({'protocol':1,'required':False},False),({'protocol':1,'required':True,'override':True},False)]:
        changed=copy.deepcopy(files);identity=copy.deepcopy(release)
        provenance=json.loads(changed['core-provenance.json']);provenance['artifactCustody']=custody
        changed['core-provenance.json']=(json.dumps(provenance,separators=(',',':'))+'\n').encode()
        identity['files']['core-provenance.json'].update(size=len(changed['core-provenance.json']),sha256=hashlib.sha256(changed['core-provenance.json']).hexdigest())
        trial(rebuilt(changed,identity),identity,accepted=accepted,runtime_qualified=accepted)
    changed=copy.deepcopy(files)
    launcher=next(name for name in changed if name in ['service-lasso','service-lasso.exe'])
    image=bytearray(changed[launcher])
    if release['target'].startswith('linux-'):
        image[18]^=1
    elif release['target'].startswith('darwin-'):
        image[4]^=1
    else:
        pe=int.from_bytes(image[60:64],'little');image[pe+4]^=1
    changed[launcher]=bytes(image)
    identity=copy.deepcopy(release)
    identity['files'][launcher]['sha256']=hashlib.sha256(changed[launcher]).hexdigest()
    provenance=json.loads(changed['core-provenance.json'])
    provenance['files'][launcher]=identity['files'][launcher]['sha256']
    changed['core-provenance.json']=(json.dumps(provenance,separators=(',',':'))+'\n').encode()
    identity['files']['core-provenance.json'].update(size=len(changed['core-provenance.json']),sha256=hashlib.sha256(changed['core-provenance.json']).hexdigest())
    trial(rebuilt(changed,identity),identity)
    changed=copy.deepcopy(files);identity=copy.deepcopy(release)
    components=json.loads(changed['core-components.json']);components['components']['lasso-api']='0'*64
    changed['core-components.json']=(json.dumps(components,separators=(',',':'))+'\n').encode()
    pin=hashlib.sha256(changed['core-components.json']).hexdigest()
    identity['files']['core-components.json'].update(size=len(changed['core-components.json']),sha256=pin)
    identity['componentManifestSha256']=pin
    provenance=json.loads(changed['core-provenance.json']);provenance['componentManifestSha256']=pin;provenance['files']['core-components.json']=pin
    changed['core-provenance.json']=(json.dumps(provenance,separators=(',',':'))+'\n').encode()
    identity['files']['core-provenance.json'].update(size=len(changed['core-provenance.json']),sha256=hashlib.sha256(changed['core-provenance.json']).hexdigest())
    trial(rebuilt(changed,identity),identity)
    passed=True
    print(json.dumps(dict(classification='generated-product-bundle-archive-refusals',sourceRevision=source,version=version,cases=count,productionAdmission=False,installedEffectsVerified=False)))
finally:
    if passed:
        shutil.rmtree(root)
    else:
        print('Retained controlled fixture',root,file=sys.stderr)
