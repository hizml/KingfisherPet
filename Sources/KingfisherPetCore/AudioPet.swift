import AppKit
import AVFoundation
import QuartzCore

/// Resolve sound and animation messages *together*: the core can put Sound
/// before or after Anim. One gesture gets one sound, never two competing probes.
extension SpriteLibrary {
    package static func clipVolume(_ clip:String, distance:Double, speed:Double) -> Float {
        let levels:[String:Double] = ["fly":0.27,"peck":0.50,"splash":0.61,"miss":0.75,
            "shake":0.63,"forage":0.66,"eat":0.68,"sing":0.79,"happy":0.86,"hatch":0.68]
        let proximity = distance.isFinite ? 1 - 0.28 * max(0,min(1,distance/900)) : 1
        let energy = ["fly","peck","shake"].contains(clip) ? min(1,0.84+0.12*speed) : 1
        return Float((levels[clip] ?? 0.8)*proximity*energy)
    }
    private func distanceFromBird(_ view:PetView?) -> Double {
        guard let f=view?.window?.frame else {return 0}
        let p=NSEvent.mouseLocation
        return hypot(f.midX-p.x,f.midY-p.y)
    }

    package static func cueName(state: String, requested: Bool, splashed: Bool,
                                manualFlight: Bool, repeatedCue: String? = nil) -> String? {
        if splashed { return "splash" }
        // The core emits Sound without a second Anim when the user repeats
        // a gesture. Keep environmental calls independent of that gesture.
        let resolved = state.isEmpty && requested ? repeatedCue ?? state : state
        switch resolved {
        case "miss", "sing", "eat", "forage", "shake", "peck": return resolved
        case "happy": return requested ? "happy" : nil
        case "egg": return "hatch"
        case "fly": return manualFlight ? "fly" : nil
        default: return requested ? "peep" : nil
        }
    }
    package static func mediaAdvanced(_ before:Double?,_ after:Double,changedTitle:Bool)->Bool {
        guard let before, before.isFinite, after.isFinite else { return false }
        return changedTitle || abs(after - before) > 0.05
    }
    func renderAudio(_ commands:[KFCore.Command],view:PetView?,direct:Bool,repeatedCue:String? = nil) {
        guard PetRun.canPlayAudio else { return }
        var state:String?
        var request=false,splash=false
        for command in commands {
            switch command {
            case .anim(let value): state=value.name
            case .effect(.splash): splash=true
            case .sound: request=true
            case .cue(.hatch): state="egg"
            case .stopSounds, .mute(true), .cue(.hidden):
                pauseAllPeeps()
                request=false
                state=nil
                splash=false
            default: break
            }
        }
        // A fresh Anim starts its own timeline, even if it repeats the same scene.
        if state != nil { endScene() }
        guard soundOn,!mutedForSleep else { return }
        guard let cue=Self.cueName(state:state ?? "",requested:request,splashed:splash,
                                   manualFlight:direct,repeatedCue:repeatedCue) else { return }
        if cue=="miss" { syncMishap(with:view); return }
        // A delayed probe can't resurrect a cancelled cue. A new gesture always supersedes it.
        let token=UUID()
        soundToken=token
        let expected=state ?? repeatedCue
        whenMediaIsQuiet { [weak self, weak view] in
            guard let self, self.soundToken == token, self.soundOn, !self.mutedForSleep else { return }
            if let expected, let view, view.state != expected { return }
            let calls = (0..<4).map { "peep_\($0)" }.filter { $0 != self.lastEffect }
            let file=cue=="peep" ? (calls.randomElement() ?? "peep_0") : cue
            self.playEffect(file, distance:self.distanceFromBird(view))
        }
    }

    func previewSound() {
        guard PetRun.canPlayAudio,soundOn,!mutedForSleep else { return }
        // A sound check is an explicit user request, independent of background media.
        // Keep a currently playing scene on its own channel.
        playEffect("peep_0", rate:1)
    }

    var liveCue:String {
        if let p=mishap, p.isPlaying { return "miss" }
        if let p=effectPlayer, p.isPlaying { return lastEffect }
        return ""
    }
    var cueElapsed:Double { mishap?.currentTime ?? effectPlayer?.currentTime ?? 0 }
    var cueRate:Float { mishap?.rate ?? effectPlayer?.rate ?? 0 }

    func pauseAllPeeps(){
        soundToken = nil
        pendingSound = nil
        effectPlayer?.stop()
        effectPlayer = nil
        endScene()
    }
    func endScene() {
        mishap?.stop()
        mishap=nil
    }
    func updateMishapRate() {
        let rate=Float(Settings.shared.speed)
        mishap?.rate=rate
        effectPlayer?.rate=rate
    }
    fileprivate func playEffect(_ name:String, rate:Float?=nil, distance:Double=0){
        guard let p=player(name) else { return }
        effectPlayer?.stop()
        effectPlayer=p
        lastEffect=name
        p.rate=rate ?? Float(Settings.shared.speed)
        p.volume=Self.clipVolume(name,distance:distance,speed:Double(p.rate))
        if !p.play() { kfLog("audio: playback failed \(name)") }
        else if PetRun.isIsolated { kfLog("audio: started \(name)") }
    }
    private func player(_ name:String) -> AVAudioPlayer? {
        guard let url=Bundle.main.url(forResource:name,withExtension:"wav"),
              let p=try? AVAudioPlayer(contentsOf:url) else {
            kfLog("audio: could not decode \(name).wav")
            return nil
        }
        p.enableRate=true
        p.prepareToPlay()
        return p
    }

    func syncMishap(with view:PetView?) {
        guard let view,view.state=="miss",soundOn,!mutedForSleep,PetRun.canPlayAudio else {
            endScene()
            return
        }
        guard mishap==nil,let player=player("miss") else { return }
        effectPlayer?.stop()
        effectPlayer=nil
        soundToken=nil
        player.volume=Self.clipVolume("miss",distance:distanceFromBird(view),speed:1)
        mishap=player
        updateMishapRate()
        whenMediaIsQuiet { [weak self,weak view,weak player] in
            guard let self,let view,let player,self.mishap===player,view.state=="miss",
                  self.soundOn,!self.mutedForSleep,view.animTime < player.duration else { return }
            player.currentTime=view.animTime
            if !player.play() { self.mishap=nil; kfLog("audio: unable to start miss") }
            else if PetRun.isIsolated { kfLog("audio: started miss at \(view.animTime)") }
        }
    }
}
