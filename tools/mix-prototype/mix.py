import sys,json,numpy as np,subprocess
from an import load,SR
from PIL import Image
G=json.load(open('beats.json'))
def bt(n): # 小節頭から始まる拍の時刻。両端は平均の拍で伸ばす
    g=G[n];b=np.array(g['beats'][g['down']:]);p=60/g['bpm'];return np.r_[b,b[-1]+p*np.arange(1,40)]
def rms(x): return np.sqrt((x**2).mean())
def wsola(x,tin,n):  # tin: 出力サンプル位置→入力秒
    N=2048;H=N//2;D=400;w=np.hanning(N+1)[:N,None];x=np.vstack([np.zeros((N*2,2)),x,np.zeros((SR*20,2))]);m=x.mean(1)
    out=np.zeros((n+2*N,2));prev=None
    for o in range(0,n+N,H):
        c=int(round(tin(o)*SR))+N*2-N//2
        c=max(D,c)
        if prev is not None:
            t=m[prev+H:prev+H+N]
            if abs(prev+H-c)<=D//4: c=prev+H   # ほぼ等速なら元の波形をそのまま続ける
            else:
                s=m[c-D:c+D+N];F=1<<13;cc=np.fft.irfft(np.fft.rfft(s,F)*np.conj(np.fft.rfft(t,F)),F)[:2*D+1]
                e=np.cumsum(np.r_[0,s**2]);e=e[N:N+2*D+1]-e[:2*D+1];c=c-D+int(np.argmax(cc/np.sqrt(e+1e-9)))
        out[o:o+N]+=x[c:c+N]*w;prev=c
    return out[N//2:N//2+n]
def make(A,a0,B,b0,name,solo=8,straight=2,tunnel=2,after=8):
    a,b=bt(A),bt(B);pa,pb=60/G[A]['bpm'],60/G[B]['bpm']
    nb=4*(solo+straight+tunnel+after);T0,T1=4*(solo+straight),4*(solo+straight+tunnel)
    # 拍ごとの長さ: 直線の終わりまで A、トンネルで B へ滑らかに
    ia=np.arange(nb+1)+4*a0;ib=np.arange(nb+1)-T1+4*b0
    da=np.diff(a[np.minimum(ia,len(a)-1)]);da[da<=0]=pa;db=np.where(ib[:-1]>=0,np.diff(b[np.maximum(ib,0)]),pb)
    r=np.clip((np.arange(nb)-T0+.5)/(T1-T0),0,1);r=r*r*(3-2*r)
    d=np.where(r==0,da,np.where(r==1,db,np.exp((1-r)*np.log(pa)+r*np.log(pb))));t=np.r_[0,np.cumsum(d)]
    n=int(t[-1]*SR);f=lambda src:(lambda o:np.interp(o/SR,t,src))
    XA=wsola(load(f'songs/{A}.flac'),f(a[np.minimum(ia,len(a)-1)]),n);XB=wsola(load(f'songs/{B}.flac'),f(np.where(ib>=0,b[np.maximum(ib,0)],b[0]+ib*pb)),n)
    s0,s1=int(t[4*solo]*SR),int(t[T1]*SR)
    XB*=rms(XA[:s0])/rms(XB[s1:])
    N=4096;H=1024;w=np.sqrt(np.hanning(N+1)[:N]);P=lambda x:np.pad(x,((N,N),(0,0)))
    def st(x): x=P(x);k=(len(x)-N)//H+1;return np.stack([np.fft.rfft(x[i*H:i*H+N]*w[:,None],axis=0) for i in range(k)])
    def ist(Z):
        y=np.zeros(((len(Z)-1)*H+N,2));
        for i,z in enumerate(Z): y[i*H:i*H+N]+=np.fft.irfft(z,N,axis=0)*w[:,None]
        return (y/2)[N:N+n]
    FA,FB=st(XA),st(XB);K=len(FA);ft=(np.arange(K)*H-N/2)/SR;beat=np.interp(ft,t,np.arange(nb+1))
    fr=np.fft.rfftfreq(N,1/SR);semi=np.round(12*np.log2(np.maximum(fr,20)/440)).astype(int)
    M0,M1=4*solo,T1;res={}
    step=lambda x,c,wd:np.clip((x-c)/wd+.5,0,1)
    # A: 3バンドのDJイコライザー
    hi=step(beat,M0+4,8);mi=step(beat,T0+4,6);lo=step(beat,T1,.12)
    mh=1/(1+(3000/np.maximum(fr,1))**4);ml=1/(1+(np.maximum(fr,1)/200)**4);mm=np.clip(1-mh-ml,0,1)
    res['dj']=hi[:,None]*mh+mi[:,None]*mm+lo[:,None]*ml
    # B: 半音ごとに塗り替える。高い音から8分音符の刻みで、低音は出口の頭で一斉に
    rng=np.random.default_rng(88);jit={k:v for k,v in zip(range(-60,80),rng.uniform(-3,3,140))}
    pos=np.clip((np.log2(12000)-np.log2(np.maximum(fr,20)))/(np.log2(12000)-np.log2(200)),0,1)
    c=M0+pos*(M1-M0-.5)+np.array([jit.get(k,0) for k in semi])*(pos>0);c=np.clip(np.round(c*2)/2,M0,M1-.5);c[fr<200]=T1
    res['lab']=step(beat[:,None],c[None],.12)
    for k,m in res.items():
        m=m[:,:,None];y=ist(FA*(1-m)+FB*m)
        e=y[:s0-N]-XA[:s0-N];snr=20*np.log10(rms(XA[:s0-N])/rms(e))
        q=s1+N*2;e2=y[q:-N]-XB[q:-N];print(k,'ミックス外の一致 %.0f dB / %.0f dB'%(snr,20*np.log10(rms(XB[q:-N])/rms(e2))),'peak %.2f'%np.abs(y).max())
        y*=min(1,.95/np.abs(y).max());g=np.ones(n);fo=int(1.5*SR);g[-fo:]=np.linspace(1,0,fo);g[:2205]=np.linspace(0,1,2205);y=y*g[:,None]
        subprocess.run(['ffmpeg','-v','error','-y','-f','f32le','-ar',str(SR),'-ac','2','-i','-','-b:a','192k',f'{name}_{k}.mp3'],input=y.astype(np.float32).tobytes(),check=True)
        # 絵: A=桃、B=水色。中央12小節
        i0,i1=np.searchsorted(ft,[t[4*(solo-2)],t[4*(solo+straight+tunnel+2)]]);W,Hh=1400,420
        ti=np.linspace(i0,i1-1,W).astype(int);fi=np.searchsorted(fr,np.geomspace(60,12000,Hh))[::-1]
        L=lambda F:np.clip((20*np.log10(np.abs(F[ti][:,fi]).mean(2)+1e-6)+5)/50,0,1).T
        mk=m[ti][:,fi,0].T;im=np.zeros((Hh,W,3));bg=np.array([18,12,36])
        im=bg+(L(FA)*(1-mk))[...,None]*(np.array([255,80,170])-bg)+(L(FB)*mk)[...,None]*(np.array([60,230,240])-bg)
        Image.fromarray(np.clip(im,0,255).astype(np.uint8)).save(f'{name}_{k}.png')
    info=dict(mix=t[4*solo],gate=t[T0],drop=t[T1],end=t[-1],bpm=[60/pa,60/pb]);print({k:np.round(v,2) for k,v in info.items()});json.dump(info,open(name+'.json','w'),default=float)
    # 拍の合い方: ミックス区間で2曲の立ち上がりのずれ
    import librosa
    u=slice(int(t[4*solo]*SR),s1);oa,ob=[librosa.onset.onset_strength(y=x[u].mean(1).astype(np.float32),sr=SR,hop_length=256) for x in (XA,XB)]
    oa-=oa.mean();ob-=ob.mean();cc=np.correlate(oa,ob,'full');z=len(ob)-1;w_=int(.12*SR/256);print('拍のずれ %.0f ms'%((np.argmax(cc[z-w_:z+w_+1])-w_)*256/SR*1000))
if __name__=='__main__':
    A,a0,B,b0,nm=sys.argv[1:6];make(A,int(a0),B,int(b0),nm)
