# Original synchronized foley. No music or recorded samples.
import numpy as np
from scipy import signal
from scipy.io.wavfile import write
sr=48000
rng=np.random.default_rng(3022)
def rnd(a,b):return rng.uniform(a,b)
audio=np.zeros((round(sr*6.60),2))
def times(d):return np.arange(int(sr*d))/sr
def place(t,x,pan=0):
 i=round(sr*t)
 audio[i:i+len(x)]+=x[:len(audio)-i,None]*np.sqrt([.5-.42*pan,.5+.42*pan])
def rustle(t,d,lo,hi,amp,pan=0,atk=.025):
 a=times(d)
 x=signal.sosfilt(signal.butter(3,[lo,hi],btype='band',fs=sr,output='sos'),rng.normal(size=len(a)))
 env=np.minimum(1,a/(d*atk))*np.exp(-4.2*a/d)*np.minimum(1,(d-a)*30/d)
 place(t,x/x.std()*env*amp,pan)
def bubble(t,f,d,vol,pan=0,slide=.64):
 a=times(d)
 phase=2*np.pi*f*(a+slide*a*a/(2*d))
 x=np.sin(phase)+.13*np.sin(2.036*phase)+.037*np.sin(4.01*phase)
 place(t,x*vol*(1-np.exp(-3800*a))*np.exp(-6.8*a/d),pan)
def chirp(t,vol,d,fs,pan):
 a=times(d)
 f=np.interp(a/d,[0,.20,.68,1],fs)*(1+.016*np.sin(2*np.pi*91*a))
 p=np.cumsum(f)*(2*np.pi/sr)
 env=np.sin(np.pi*a/d)**1.6
 place(t,vol*(np.sin(p)+.18*np.sin(2*p)+.047*np.sin(3*p))*env,pan)
 rustle(t,d,1700,5100,.02*vol,pan,.18)
def splash(t,k,p):
 rustle(t,.17,75,440,.078*k,p)
 rustle(t+.006,.36,800,7700,.022*k,p)
 rustle(t+.025,.55,230,1800,.037*k,p)
 for j in range(100):
  u=rng.exponential(.086)
  f=200+2400*rnd(0,1)**1.6+920*u
  bubble(t+u,f,rnd(.017,.085),.026*k*rnd(.33,1.16)*np.exp(-u*1.5),p+rnd(-.3,.3),rnd(.13,1.09))
for at in [.312,1.346]:
 bubble(at,930,.063,.037,.36);rustle(at,.097,860,3660,.008,.38)
 splash(at+.19,.24,.44)
chirp(.193,.036,.09,[1610,2540,2700,2070],-.41)
rustle(.31,.267,800,4250,.012,-.4,.21)
rustle(.69,.36,400,3900,.012,-.4,.31)
rustle(1.224,.133,135,1040,.029,-.24)
bubble(1.226,202,.073,.02,-.2,-.35)
rustle(1.47,.21,670,2600,.012,-.29,.18)
for t,p in [(1.788,-.3),(1.94,-.14),(2.082,.0),(2.258,.17)]:
 rustle(t,.21,134,1650,.022,p,.31)
 rustle(t,.18,1500,5600,.007,p,.36)
rustle(2.24,.32,95,2100,.028,.27,.52)
splash(2.518,1.22,.26)
bubble(2.53,166,.236,.12,.22,-.74)
for t,f,p in [(2.778,901,.30),(2.89,1590,.05),(3.01,1285,.46),(3.11,716,.32)]:
 bubble(t,f,.09,.027,p);rustle(t,.045,550,5090,.005,p)
splash(3.148,.27,.87)
rustle(3.366,.31,230,3100,.015,.04,.33)
splash(3.58,.21,.04)
bubble(3.79,581,.115,.039,0,.73)
rustle(3.99,.16,100,750,.035,.05)
bubble(4.355,1405,.102,.025,-.29)
bubble(4.612,1068,.107,.025,.31)
rustle(4.71,.104,780,3600,.005,0)
rustle(4.992,.162,470,3310,.005,0,.29)
bubble(5.784,642,.20,.073,.29,1.2)
rustle(5.785,.098,1090,7200,.012,.29)
bubble(5.84,1380,.095,.027,.31,1.0)
chirp(6.032,.035,.12,[1240,1760,1650,2120],.08)
for c in range(2):
 ir=rng.normal(size=int(sr*.22))*np.exp(-np.arange(int(sr*.22))/(.039*sr))
 ir[:520]=0;ir=ir/np.linalg.norm(ir)
 audio[:,c]+=.12*signal.fftconvolve(audio[:,c],ir)[:len(audio)]
audio=signal.sosfilt(signal.butter(2,60,fs=sr,btype='highpass',output='sos'),audio,axis=0)
audio=np.tanh(audio*3.85)*.86
write('foley.wav',sr,(audio*32767).astype('int16'))
