"""Original short calls and physical effects, at a single sample rate for all clients."""
from pathlib import Path
import numpy as np
from scipy import signal
from scipy.io import wavfile
import foley as f
sr=f.sr
out=Path(__file__).resolve().parents[2]/'Resources'
web=out.parent/'windows/public'
def save(name,duration,peak):
    raw=f.audio[:round(duration*sr)].mean(axis=1)
    raw=signal.sosfilt(signal.butter(2,85,fs=sr,btype='highpass',output='sos'),raw)
    raw=signal.resample_poly(raw,1,2)
    x=raw/(np.max(abs(raw))+1e-12)
    x=np.tanh(1.68*x)*peak
    x[:96]*=np.linspace(0,1,96); x[-240:]*=np.linspace(1,0,240)
    if name=='miss':
        # Preserve the quiet lead-in, tail and chirps. Replace only the impact.
        t=np.arange(len(x))/24000
        window=np.interp(t,[2.425,2.514,2.81,3.127],[0,1,1,0])
        x*=1-window
        watercue=wavfile.read(out/'splash.wav')[1].astype(float)/32768
        i=round(2.49*24000)
        x[i:i+len(watercue)]+=.94*watercue
    wave=(np.clip(x,-.95,.95)*32767).astype('<i2')
    wavfile.write(out/(name+'.wav'),24000,wave)
    (web/(name+'.wav')).write_bytes((out/(name+'.wav')).read_bytes())
    print(name,'%.3f s   %.2f dB peak   %.2f dB rms'%(len(wave)/24000,20*np.log10(abs(x).max()),10*np.log10(np.mean(x*x))))
    f.audio.fill(0)
def call(at,sec,hz,gain=.137):
    t=f.times(sec)
    pos=t/sec
    h=np.interp(pos,np.linspace(0,1,len(hz)),hz)
    h*=1+.007*np.sin(2*np.pi*(59*t+115*t*t))+.004*np.sin(2*np.pi*124*t)
    phase=np.cumsum(h)*2*np.pi/sr
    env=(1-np.exp(-pos*22))*(1-np.exp(-14*(1-pos)))*(.68+.32*np.sin(np.pi*pos))*(1-.29*pos)
    wave=(np.sin(phase)+.128*np.sin(2*phase+.37)+.036*np.sin(3*phase+.5))*env
    f.place(at,wave*gain)
    f.place(at+.019,wave*.079*gain)
    f.rustle(at,sec,2300,4800,.093*gain,atk=.2)
# Maintain the underwater swish, tail flicks, splash and drip from the film.
miss_audio=f.audio.copy()
f.audio.fill(0)
# Original synthesized calls. A short, lightly descending tseee with a breathy onset.
# Tuned for a nearby desktop speaker, not an amplitude-calibrated field recording.
def whistle(at,duration,high,low,gain,variation):
    t=f.times(duration)
    u=t/duration
    rng=np.random.default_rng(781+variation)
    flutter=rng.normal(0,7,17)
    pitch=np.interp(u,[0,.025,.085,.33,.65,.86,.97,1],
        [high*.965,high*.993,high,high*.991,.51*(high+low),low*1.035,low,low*.98])
    pitch+=np.interp(u,np.linspace(0,1,len(flutter)),flutter)+16*np.sin(t*2*np.pi*72)
    phase=2*np.pi*np.cumsum(pitch)/sr
    env=np.minimum(1,u/.043)*(1-u**2.8)**.82*(.94+.035*np.sin(t*2*np.pi*47))
    noise=signal.sosfilt(signal.butter(3,[2800,8600],btype="bandpass",fs=sr,output="sos"),rng.normal(0,1,len(t)))
    tone=(np.sin(phase)+.048*np.sin(2*phase+.1)+noise*(.034+.15*np.exp(-u*22)))*env*gain
    f.place(at,tone);f.place(at+.021,tone*.064);f.place(at+.047,tone*.027)
for i,(length,hi,lo) in enumerate([(.179,4960,4270),(.126,4740,4180),(.174,5140,4530),(.119,4820,4080)]):
    whistle(.007,length,hi,lo,.109,i)
    save("peep_"+str(i),.292 if i in [0,2] else .18,.164)
for at,q in [(0,.4),(.22,.55),(.42,1),(.46,.61),(.52,.55),(.69,.40)]:
    f.rustle(at,.055,1200,6400,.088*q)
    f.rustle(at,.092,380,1430,.051*q)
    f.bubble(at+.003,554,.076,.11*q,0,-.43)
call(1.016,.107,[1560,2470,2340,1660])
call(1.161,.097,[2260,2810,2000,1600],.09)
save('hatch',1.33,.52)
for j in range(3):
    at=.016+j*.125
    f.rustle(at,.143,176,985,.105-j*.025,atk=.34)
    f.rustle(at+.011,.109,1150,4130,.033-j*.009,atk=.26)
save('fly',.448,.34)
for j in range(6):
    at=.043+j*.112
    f.rustle(at,.107,465,3725,.066,atk=.28)
    f.bubble(at+.024,1020+f.rnd(-390,675),.086,.12)
f.rustle(.71,.24,580,3940,.026,atk=.28)
f.bubble(.83,1220,.071,.044,0,.38)
save('shake',1.4,.49)
f.rustle(.017,.16,930,5400,.022);f.bubble(.103,760,.07,.03)
f.rustle(.37,.22,243,1250,.046,atk=.35)
f.bubble(.733,375,.16,.095,0,-.54);f.bubble(.834,540,.14,.06,0,-.33)
call(1.012,.09,[1600,2210,1940,1660],.072)
save('eat',1.4,.55)
# One bright tap for each impact. Decaying inharmonic resonances of a small panel.
t=f.times(.215)
f.rustle(.002,.018,1050,7730,.104)
f.rustle(.003,.043,345,1366,.092)
for hz,delay,amp,fall in [(923,.003,.105,.021),(2286,.001,.071,.032),(3681,.002,.042,.024),(6319,.001,.027,.012)]:
    f.place(delay,amp*np.sin(2*np.pi*hz*t)*np.exp(-t/fall))
save('peck',.24,.52)
# A little rolling water, with a soft attack instead of a short broadband thump.
# The deterministic local stream keeps all other actions bit identical.
# Advance the original foley stream but discard its transient so later cues retain their timbre.
f.splash(.008,.81,0)
f.audio.fill(0)
rng = np.random.default_rng(284)
def water(d):
    t=f.times(d)
    wash = np.zeros_like(t)
    for lo,hi,atk,delay,fall,amp in [(210,710,.053,0,.108,.39),(600,1600,.048,.023,.11,.21),(1500,3200,.042,.035,.067,.065)]:
        u=np.maximum(0.,t-delay)
        z=signal.sosfilt(signal.butter(2,[lo,hi],btype='band',fs=sr,output='sos'),rng.standard_normal(len(t)))
        wash += z/np.std(z) * amp * (1-np.exp(-u/atk))**2 * np.exp(-u/fall)
    for dt,hz,a in [(.038,355,.19),(.094,541,.13),(.162,705,.081),(.235,478,.083),(.322,940,.049),(.415,675,.038)]:
        u=np.maximum(0,t-dt)
        wash += a*np.sin(2*np.pi*hz*(u+1.7*u*u)) * (1-np.exp(-u/.012))**2 * np.exp(-u/.034)
    return wash*np.minimum(1.,(d-t)/.09)
f.place(0.,water(.746))
save('splash',.746,.133)
f.audio[:]=miss_audio
save('miss',6.6,.88)
call(.014,.082,[1620,2400,2730,2510]);call(.133,.14,[2450,3100,2980,1860],.121)
save('happy',.34,.435)
whistle(.041,.152,4840,4180,.10,5)
whistle(.368,.120,5130,4540,.067,6)
whistle(.748,.181,4910,4210,.093,7)
save("sing",1.14,.165)
# One peck on contact, a tug on the worm, then the swallow. No second catch.
f.rustle(.226,.25,500,2300,.015,atk=.36)
f.rustle(.499,.078,510,3640,.10)
f.bubble(.525,493,.052,.108,0,-.27)
f.rustle(.619,.237,1500,5330,.019,atk=.26)
f.bubble(.755,663,.108,.032,0,.43)
f.bubble(1.221,354,.167,.089,0,-.54)
f.bubble(1.318,510,.105,.036,0,-.26)
save('forage',1.8,.49)
