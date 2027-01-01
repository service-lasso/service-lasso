"""Check the exact generated seed delta, excluding only parent write time."""
import hashlib
import json
import re

PARENT='.service-lasso/native-state'
FILES=(PARENT+'/state.json',PARENT+'/accepted.json')
RAW=json.dumps({'schemaVersion':'service-lasso.native-state.v1','generation':0,'documents':{}},separators=(',',':')).encode()
DIGEST=hashlib.sha256(RAW).hexdigest()


def verify(before,after):
    if type(before) is not dict or type(after) is not dict or PARENT not in before or PARENT not in after:
        raise ValueError('seed delta unavailable')
    if set(after)-set(before)!=set(FILES) or set(before)-set(after):raise ValueError('seed delta unavailable')
    expected=dict(before);actual=dict(after)
    for name in FILES:
        row=actual.pop(name)
        if (type(row) not in (list,tuple) or len(row)!=4 or row[0]!='file' or type(row[1]) not in (list,tuple)
                or len(row[1])!=9 or any(type(value) is not int or value<0 for value in row[1])
                or type(row[2]) is not str or not re.fullmatch(r'[0-9a-f]{64}',row[2]) or row[1][3]&0x410 or row[1][4]!=1 or (row[1][5]<<32|row[1][6])!=len(RAW)
                or not (row[1][1] or row[1][2]) or row[3]!=DIGEST):raise ValueError('seed delta unavailable')
    b,a=expected[PARENT],actual[PARENT]
    if (type(b) not in (list,tuple) or type(a) not in (list,tuple) or len(b)!=4 or len(a)!=4
            or b[0]!='directory' or a[0]!='directory' or len(b[1])!=9 or len(a[1])!=9):raise ValueError('seed delta unavailable')
    row=list(a);row[1]=tuple(a[1][:7])+tuple(b[1][7:]);actual[PARENT]=tuple(row)
    if expected!=actual:raise ValueError('seed delta unavailable')
