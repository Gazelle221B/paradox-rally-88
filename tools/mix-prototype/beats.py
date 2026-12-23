import sys,json,numpy as np,librosa
def info(f,bpm):
    import an;x=an.load(f).mean(1);sr=22050;y=librosa.resample(x,orig_sr=44100,target_sr=sr);H=256
    on=librosa.onset.onset_strength(y=y,sr=sr,hop_length=H)
    _,b=librosa.beat.beat_track(onset_envelope=on,sr=sr,hop_length=H,start_bpm=bpm,tightness=400,trim=False)
    t=librosa.frames_to_time(b,sr=sr,hop_length=H)
    k=np.polyfit(np.arange(len(t)),t,1);res=t-np.polyval(k,np.arange(len(t)))
    M=np.abs(librosa.stft(y,hop_length=H));fr=librosa.fft_frequencies(sr=sr)
    lo=np.maximum(np.diff(np.log1p(M[fr<120]),axis=1),0).sum(0)
    C=librosa.feature.chroma_cqt(y=y,sr=sr,hop_length=H)
    n=len(b)//4*4
    seg=np.array([C[:,b[i]:b[i+1]].mean(1) for i in range(len(b)-1)]+[C[:,b[-1]:].mean(1)])
    ch=np.r_[0,1-(seg[1:]*seg[:-1]).sum(1)/np.linalg.norm(seg[1:],axis=1)/np.linalg.norm(seg[:-1],axis=1)]
    lw=np.array([lo[max(0,i-3):i+4].max() for i in b])
    sc=[(ch[o::4].mean()/ch.mean(),lw[o::4].mean()/lw.mean()) for o in range(4)]
    d=int(np.argmax([a+c for a,c in sc]))
    maj=np.array([6.35,2.23,3.48,2.33,4.38,4.09,2.52,5.19,2.39,3.66,2.29,2.88]);mi=np.array([6.33,2.68,3.52,5.38,2.6,3.53,2.54,4.75,3.98,2.69,3.34,3.17])
    c=C.mean(1);N='C C# D Eb E F F# G Ab A Bb B'.split()
    ks=sorted([(np.corrcoef(c,np.roll(p,i))[0,1],N[i]+s) for i in range(12) for p,s in((maj,''),(mi,'m'))])[::-1][:3]
    r=librosa.feature.rms(y=y,hop_length=H)[0]
    bars=[20*np.log10(r[b[i]:(b[i+4] if i+4<len(b) else None)].mean()) for i in range(d,len(b)-3,4)]
    return dict(bpm=60/k[0],res=float(np.abs(res).max()),beats=t.tolist(),down=d,sc=sc,keys=ks,bars=bars)
if __name__=='__main__':
    o={}
    for a in sys.argv[1:]:
        n,b=a.split('=');i=o[n]=info(f'songs/{n}.flac',float(b))
        print(n,'%.2f BPM'%i['bpm'],'ずれ最大%.0fms'%(i['res']*1000),'頭拍',i['down'],[tuple(round(float(v),2) for v in s) for s in i['sc']],[(k,round(float(c),2)) for c,k in i['keys']]);print('  ',' '.join('%d:%.0f'%(j,v) for j,v in enumerate(i['bars'])))
    p='beats.json';import os;q=json.load(open(p)) if os.path.exists(p) else {};q.update({n:{k:v for k,v in i.items() if k in('bpm','beats','down')} for n,i in o.items()});json.dump(q,open(p,'w'),default=float)
