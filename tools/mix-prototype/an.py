import sys,subprocess,numpy as np
SR=44100
def load(f): return np.frombuffer(subprocess.run(['ffmpeg','-v','error','-i',f,'-ac','2','-ar',str(SR),'-f','f32le','-'],capture_output=True).stdout,np.float32).reshape(-1,2).copy()
def grid(x,bpm):
    m=x.mean(1);h=256;n=1024
    S=np.abs(np.fft.rfft(np.lib.stride_tricks.sliding_window_view(m,n)[::h]*np.hanning(n)))
    f=np.fft.rfftfreq(n,1/SR);t=(np.arange(len(S)-1)+1)*h/SR+n/2/SR
    d=np.maximum(np.diff(np.log1p(20*S),axis=0),0);on=d.sum(1);on-=on.mean();lo=np.maximum(np.diff(np.log1p(20*S[:,f<150]),axis=0),0).sum(1)
    best=max(((np.abs((on*np.exp(-2j*np.pi*t*b/60)).sum()),b) for b in np.arange(bpm*.96,bpm*1.04,.01)))[1]
    sc=[]
    p=60/best
    for k in np.arange(0,p,.003):
        i=np.searchsorted(t,np.arange(k,t[-1],p));i=i[i<len(on)];sc.append((lo[i].sum()/lo.std()+on[i].sum()/on.std(),k))
    ph=max(sc)[1]
    return best,ph
if __name__=='__main__':
    for a in sys.argv[1:]:
        f,b=a.rsplit('=',1);x=load(f);bp,ph=grid(x,float(b));p=60/bp
        print(f,'bpm %.2f'%bp,'phase %.3f'%ph,'len %.1f'%(len(x)/SR))
        r=[np.sqrt((x[int((ph+i*4*p)*SR):int((ph+(i+1)*4*p)*SR)]**2).mean()) for i in range(int((len(x)/SR-ph)/(4*p)))]
        print(' bars rms(dB):',' '.join('%.0f'%(20*np.log10(v+1e-6)) for v in r))
