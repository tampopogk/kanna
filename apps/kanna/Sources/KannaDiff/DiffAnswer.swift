public enum DiffAnswer {
    public static func showsLatest(latest: String?, answered: String?) -> Bool {
        guard let latest else { return false }
        return answered == nil || answered == latest
    }
}
