import Foundation

/// Local dates only. Illustrations come from the installed sprites.
package enum GrowthAlbum {
    static let keys = ["fish", "sing", "forage", "visit", "hatch"]
    static var items: [(id:String, art:String, title:String)] {
        let t = RiverStyle.text
        return [
            ("fish","fly_fish_3",t("第一次捕鱼成功","First catch")),
            ("sing","sing_3",t("第一次唱歌","First song")),
            ("forage","forage_3",t("第一次找虫","First bug hunt")),
            ("visit","visitor_idle_1",t("邻居第一次来访","First visitor")),
            ("hatch","egg_3",t("第一只雏鸟","First chick"))
        ]
    }
    static var count: Int { keys.filter { date($0) != nil }.count }
    private static let prefix = "kingfisher.album."
    static func mark(_ id:String) { mark(id, at:Date(), in:PetRun.defaults) }
    package static func mark(_ id:String, at instant:Date, in store:UserDefaults) {
        guard keys.contains(id), date(id, in: store) == nil else { return }
        let local=Calendar(identifier:.gregorian).dateComponents(in:.current,from:instant)
        guard let y=local.year,let m=local.month,let d=local.day else {return}
        store.set(String(format:"%04d-%02d-%02d",y,m,d),forKey:prefix+id)
    }
    static func date(_ id:String) -> String? { date(id,in:PetRun.defaults) }
    package static func date(_ id:String, in store:UserDefaults) -> String? {
        guard keys.contains(id), let stamp=store.string(forKey:prefix+id),
              stamp.range(of:"^[0-9]{4}-[0-9]{2}-[0-9]{2}$", options:.regularExpression) != nil else { return nil }
        return stamp
    }
}
