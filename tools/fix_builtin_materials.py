# Built-in(Standard)材質の色・金属感・つやを .mat から読み、glb に戻す
import sys,json,struct,re,glob,os
src,matdir,dst=sys.argv[1:4]
b=open(src,'rb').read(); n=struct.unpack('<I',b[12:16])[0]; j=json.loads(b[20:20+n]); rest=b[20+n:]
lin=lambda c: c/12.92 if c<=.04045 else ((c+.055)/1.055)**2.4
M={}
for f in glob.glob(os.path.join(glob.escape(matdir),'**','*.mat'),recursive=True):
    t=open(f,encoding='utf8').read(); g=lambda k:float(re.search(r'- %s: ([-\d.e]+)'%k,t)[1])
    col=lambda k:[float(x) for x in re.search(r'- %s: \{r: ([-\d.e]+), g: ([-\d.e]+), b: ([-\d.e]+), a: ([-\d.e]+)\}'%k,t).groups()]
    M[re.search(r'm_Name: (.+)',t)[1].strip()]=(col('_Color'),g('_Metallic'),g('_Glossiness'),int(g('_Mode')),col('_EmissionColor'),'_EMISSION' in t.split('m_SavedProperties')[0],g('_Cutoff'))
for m in j['materials']:
    if m['name'] not in M: print('NG',m['name']); continue
    c,me,gl,mode,em,on,cut=M[m['name']]; p=m.setdefault('pbrMetallicRoughness',{})
    p['baseColorFactor']=[lin(min(1,x)) for x in c[:3]]+[c[3] if mode>=2 else 1]
    if 'metallicRoughnessTexture' not in p: p['metallicFactor']=me; p['roughnessFactor']=1-gl
    if mode==1: m['alphaMode']='MASK'; m['alphaCutoff']=cut
    if mode>=2: m['alphaMode']='BLEND'
    print(m['name'],[round(x,3) for x in c],me,gl,mode,'em' if on else '',[round(x,2) for x in em[:3]] if on else '', m.get('emissiveFactor'))
s=json.dumps(j,separators=(',',':')).encode(); s+=b' '*(-len(s)%4)
o=struct.pack('<II',len(s),0x4E4F534A)+s+rest
open(dst,'wb').write(struct.pack('<4sII',b'glTF',2,12+len(o))+o)
