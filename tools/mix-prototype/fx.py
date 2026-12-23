import sys,json,numpy as np,subprocess
from an import load,SR
from mix import bt,wsola,rms,G
from PIL import Image
def filt(x,fn):  # fn(秒の配列,周波数)→ゲイン。時間で動くフィルター
    N=2048;H=512;w=np.sqrt(np.hanning(N+1)[:N])[:,None];n=len(x);p=np.pad(x,((N,N),(0,0)));y=np.zeros_like(p);fr=np.fft.rfftfreq(N,1/SR)
    for i in range(0,len(p)-N,H): y[i:i+N]+=np.fft.irfft(np.fft.rfft(p[i:i+N]*w,axis=0)*fn((i-N/2)/SR,fr)[:,None],N,axis=0)*w
    return (y/2)[N:N+n]
hp=lambda f,c:1/(1+(c/np.maximum(f,1))**6)
lp=lambda f,c:1/(1+(f/c)**6)
def fade(x,a=.004,b=.004):
    x=x.copy();i,j=int(a*SR),int(b*SR)
    if i:x[:i]*=np.linspace(0,1,i)[:,None]
    if j:x[-j:]*=np.linspace(1,0,j)[:,None]
    return x
def vari(x,pos):  # テープの速さを変える(音程も動く)
    q=pos*SR;i=np.clip(q.astype(int),0,len(x)-2);f=(q-i)[:,None];return x[i]*(1-f)+x[i+1]*f
def bars(n):
    x=load(f'songs/{n}.flac');b=bt(n);k=[i for i in range((len(b)-1)//4) if b[4*i+4]<len(x)/SR-.3]
    r=np.array([20*np.log10(rms(x[int(b[4*i]*SR):int(b[4*i+4]*SR)])+1e-6) for i in k]);return x,b,r
def peak(r,need):  # 山の小節: 直前2小節より大きくなり、その後も大きい所
    s={i:r[i:i+4].mean()*1.5+r[i]-r[i-2:i].mean() for i in range(6,len(r)-need+1)};return max(s,key=s.get)
def go(kind,A,B,name,b0=None):
    xa,ba,ra=bars(A);xb,bb,rb=bars(B);pa,pb=60/G[A]['bpm'],60/G[B]['bpm']
    na=8;nb=8 if pb<.55 else 6
    b0=peak(rb,min(nb,len(rb)-8)) if b0 is None else b0;nb=min(nb,len(rb)-b0)
    a0=max(0,min(peak(ra,8),len(ra)-na-3))
    A0=ba[4*a0];gate=ba[4*(a0+na)]-A0;xa=xa*rms(xb[int(bb[4*b0]*SR):int(bb[4*(b0+nb)]*SR)])/rms(xa[int(A0*SR):int((A0+gate)*SR)])
    tb=max(1,round(3.6/(4*pb))) if kind not in('cut','roll') else 2
    TL={'cut':sum(np.diff(ba[4*(a0+na):4*(a0+na+2)+1])),'roll':0}.get(kind,4*tb*pb)
    if kind=='roll':
        seg=[4]+[2]*2+[1]*4+[.5]*4+[.25]*8; tot=sum(seg);u=np.cumsum([0]+seg[:-1])/tot;sg=[s*np.exp(np.log(pa)+(np.log(pb)-np.log(pa))*v) for s,v in zip(seg,u)];TL=sum(sg)+pb/2
    drop=gate+TL;bs=int(bb[4*b0]*SR);be=int(bb[4*(b0+nb)]*SR);n=int(drop*SR)+be-bs
    YA=np.zeros((n,2));YB=np.zeros((n,2));g,d=int(gate*SR),int(drop*SR);sA=int(A0*SR)
    def put(Y,x,t):
        i=int(t);x=x[max(0,-i):];i=max(0,i);x=x[:max(0,n-i)];Y[i:i+len(x)]+=x
    put(YB,fade(xb[bs:be],.002,.004),d)
    if kind=='cut':
        a=xa[sA:sA+d].copy();nx=np.arange(0,41);t=np.r_[ba[4*a0:4*a0+41]-A0]
        z=wsola(xb,lambda o:np.interp(o/SR,t,bb[np.maximum(4*b0-40+nx,0)]),d)   # 前の曲の拍に合わせた次の曲
        on=[(27.5,28),(31,31.5),(31.5,32),(33,34),(35,36),(36.5,37),(37.5,38),(38.5,39),(39,40)]
        m=np.zeros(d);T=lambda q:np.interp(q,nx,t)
        for p,q in on:m[int(T(p)*SR):int(T(q)*SR)]=1
        k=np.hanning(265);k/=k.sum();m=np.convolve(m,k,'same')[:,None];z*=1.0
        put(YA,a*(1-m),0);put(YB,z*m,0)
    if kind=='echo':
        put(YA,fade(xa[sA:sA+g],.002,.006),0);dl=int(.75*pb*SR);w0=xa[sA+g-int(1.0*pa*SR):sA+g]
        w0=fade(w0[:dl],.004,.02)
        for i in range(1,12):
            t=g+(i-1)*dl;v=1.1*.84**(i-1);p=np.array([[1,.35],[.35,1]])[i%2]
            e=filt(np.pad(w0,((0,2000),(0,0))),lambda _,f:hp(f,110+45*i)*lp(f,10000*.88**i));put(YA,e*v*p,t)
        ms=int(TL*SR);z=xb[max(0,bs-ms):bs];z=np.pad(z,((ms-len(z),0),(0,0)))
        z=filt(z,lambda s,f:hp(f,np.interp(s,[0,TL],[2500,220])))*np.clip(np.linspace(-.1,1,ms),0,1)[:,None];put(YB,fade(z),g)
    if kind=='roll':
        put(YA,xa[sA:sA+g],0);t=gate;src=sA+g-int(4*pa*SR)
        for s,l,v in zip(seg,sg,u):
            L=int(l*SR);x=xa[src:src+L];c=30*(120)**v
            put(YA,fade(filt(np.pad(x,((0,3000),(0,0))),lambda _,f:hp(f,c))[:L],.002,.003)*(1+.25*v),t*SR);t+=l
        q=int((TL-pb/2)*SR);rn=np.random.default_rng(8).normal(0,.16,(q,2));e=np.linspace(0,1,q)[:,None]**2
        put(YB,fade(filt(rn*e,lambda s,f:hp(f,500*12**(s/TL))),.01,.004),g)
    if kind=='tape':
        put(YA,xa[sA:sA+g],0);L=min(TL*.6,2.0);k=int(L*SR);v=(1-np.linspace(0,1,k))**1.3;pos=(sA+g)/SR+np.cumsum(v)/SR
        x=vari(xa,pos)*np.clip((1-np.linspace(0,1,k))*4,0,1)[:,None];put(YA,x,g)
        ms=int(TL*SR);z=xb[max(0,bs-ms):bs];z=np.pad(z,((ms-len(z),0),(0,0)));z=filt(z,lambda s,f:lp(f,np.interp(s,[0,TL],[250,1800])))*np.clip(np.linspace(-1,1,ms),0,1)[:,None]*.8;put(YB,fade(z),g)
    if kind=='spin':
        put(YA,xa[sA:sA+g],0);k=int(.95*SR);u=np.linspace(0,1,k);v=np.interp(u,[0,.06,.16,.45,1],[1,0,-5,-3.2,-.3]);x=vari(xa,(sA+g)/SR+np.cumsum(v)/SR)
        x=filt(x,lambda s,f:hp(f,250))*np.interp(u,[0,.85,1],[1.5,1.1,0])[:,None];put(YA,x,g);w0=x[-int(.55*SR):-int(.2*SR)]
        for i in range(1,8):put(YA,fade(w0,.01,.05)*.55*.62**(i-1),g+k+(i-1)*int(.5*pb*SR))
        ms=int(TL*SR);z=xb[max(0,bs-ms):bs];z=np.pad(z,((ms-len(z),0),(0,0)));q=np.zeros(ms);c=int((TL-2*pb)*SR);q[c:]=1;z=filt(z*q[:,None],lambda s,f:hp(f,350))
        z[:c]=0;put(YB,fade(z),g)
    y=YA+YB;pk=np.abs(y).max();s=min(1,.95/pk);y*=s
    f=int(1.2*SR);y[-f:]*=np.linspace(1,0,f)[:,None];y[:2205]*=np.linspace(0,1,2205)[:,None]
    subprocess.run(['ffmpeg','-v','error','-y','-f','f32le','-ar',str(SR),'-ac','2','-i','-','-b:a','192k',f'{name}.mp3'],input=y.astype(np.float32).tobytes(),check=True)
    a,b=gate-16*pa,min(drop+8*pb,n/SR);W,Hh,N=1400,420,4096;fr=np.fft.rfftfreq(N,1/SR);fi=np.searchsorted(fr,np.geomspace(60,12000,Hh))[::-1];w=np.hanning(N)[:,None]
    def L(Y):
        Y=np.pad(Y,((N,N),(0,0)));return np.stack([np.clip((20*np.log10(np.abs(np.fft.rfft(Y[int(t*SR)+N//2:int(t*SR)+N//2+N]*w,axis=0)).mean(1)[fi]+1e-6)+5)/50,0,1) for t in np.linspace(a,b,W)],1)
    bg=np.array([18,12,36]);im=bg+L(YA)[...,None]*(np.array([255,80,170])-bg)+L(YB)[...,None]*(np.array([60,230,240])-bg)
    Image.fromarray(np.clip(im,0,255).astype(np.uint8)).save(f'{name}.png')
    json.dump(dict(a=a,b=b,gate=gate,drop=drop,bpm=[60/pa,60/pb]),open(name+'.json','w'),default=float)
    sec=lambda p,q:20*np.log10(rms(y[int(p*SR):int(q*SR)])+1e-6)
    print(kind,A,a0,'→',B,b0,'gate %.2f drop %.2f 全%.1f秒 倍率%.2f'%(gate,drop,n/SR,s),'音量 前%.1f つなぎ%.1f 後%.1f dB'%(sec(gate-4,gate),sec(gate,drop),sec(drop,drop+4)))
if __name__=='__main__':
    for a in sys.argv[1:]:go(*a.split(','))
