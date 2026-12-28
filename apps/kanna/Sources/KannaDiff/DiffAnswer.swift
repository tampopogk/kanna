public enum DiffAnswer {
    public static func showsLatest(latest: String?, answered: String?, shown: String?) -> Bool {
        guard let latest, latest != shown else { return false }
        return answered == nil || answered == latest
    }
}
