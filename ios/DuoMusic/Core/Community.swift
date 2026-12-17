import Foundation

/// A directory song never encodes the node's ID, media URLs, cover or path.
struct CommunitySong: Codable, Hashable {
    let title: String
    let artist: String
    let album: String
    let duration: Double
    let explicit: Bool?
    let isrc: String?
    let recordingId: String?
    let releaseId: String?
    let artistMbid: String?
    let genre: String?
    let year: Int?
    init(track: Track) {
        title=track.title; artist=track.artist; album=track.album; duration=track.duration
        explicit=track.explicit; isrc=track.isrc; recordingId=track.recordingId
        releaseId=track.releaseId; artistMbid=track.artistMbid; genre=track.genre; year=track.year
    }
}

/// Only portable song metadata may leave the current music node.
/// Materialize each slice independently so later batches start at index zero.
struct CommunityResolveBatch: Encodable {
    let tracks: [CommunitySong]
    let modules: Bool

    init(_ songs: ArraySlice<CommunitySong>, modules: Bool) {
        self.tracks = Array(songs)
        self.modules = modules
    }

    func json() throws -> Any {
        try JSONSerialization.jsonObject(with: JSONEncoder().encode(self))
    }
}

struct CommunityMatches: Decodable {
    struct Choice: Decodable { let track: Track; let score: Int }
    struct Row: Decodable { let index: Int; let state: String; let choices: [Choice] }
    let matches: [Row]
    func ordered(count: Int, access: MusicAccess) throws -> [Track?] {
        let sorted = matches.sorted { $0.index < $1.index }
        guard sorted.map(\.index) == Array(0..<count) else { throw DirectoryError.unsupported }
        return sorted.map { row -> Track? in
            guard ["likely","exact"].contains(row.state), let best=row.choices.first, best.score >= 90,
                  CatalogId.isValid(best.track.id),
                  let prefix=best.track.id.split(separator:":").first,
                  access.sources?.contains(String(prefix)) != false,
                  access.cleanOnly != true || !best.track.explicit else { return nil }
            for other in row.choices.dropFirst() where other.score == best.score {
                if let left=best.track.isrc, let right=other.track.isrc, left != right { return nil }
                if let left=best.track.recordingId, let right=other.track.recordingId, left != right { return nil }
            }
            return best.track
        }
    }
}

struct CommunityPerson: Decodable, Identifiable {
    let id: String
    let name: String
    let username: String
    let visibility: String?
    let bio: String?
    let requests: Bool?
}
struct CommunityArtist: Decodable, Identifiable {
    let id: String
    let name: String
    let followers: Int
    let following: Bool
    let alerts: Bool
    let bio: String?
    let verified: Bool
}
struct CommunityList: Decodable, Identifiable {
    let id: String
    let title: String
    let description: String
    let count: Int
    let author: CommunityPerson
    let mine: Bool
    let saved: Bool
    let visibility: String
    let tracks: [CommunitySong]?
}
struct CommunitySummary: Decodable {
    let username: String
    let profile: CommunityPerson?
    let friends: [CommunityPerson]
    let following: [CommunityPerson]
    let requests: [CommunityPerson]
    let outgoing: [CommunityPerson]
    let artists: [CommunityArtist]
    let lists: [CommunityList]
    let unread: Int
}
struct CommunityProfile: Decodable {
    let profile: CommunityPerson
    let visible: Bool
    let artists: [CommunityArtist]?
    let lists: [CommunityList]?
}
struct CommunityNotice: Decodable, Identifiable {
    let id: Int
    let person: CommunityPerson
    let kind: String
    let seen: Bool
}
struct CommunityPost: Decodable, Identifiable {
    struct Body: Decodable {
        let title: String?
        let message: String?
        let song: CommunitySong?
    }
    let id: String
    let person: CommunityPerson
    let body: Body
}
struct CommunityPage<T: Decodable>: Decodable {
    let items: [T]
}

enum CommunityResource: String {
    case home, people, artists, playlists, relationship, profile, notices, posts, feed
}
extension MusicDirectory {
    static func community<T: Decodable>(_ resource: CommunityResource, issuer: String?, id: String? = nil,
                                        query: String? = nil, body: [String:Any]? = nil) async throws -> T {
        guard let account=DirectorySession.load(), account.issuer == issuer else { throw DirectoryError.expired }
        var path="/v1/community/"+resource.rawValue
        var parts=URLComponents()
        if let id {
            guard UUID(uuidString:id) != nil else { throw DirectoryError.unsupported }
            parts.queryItems=[URLQueryItem(name:"id",value:id)]
        } else if let query {
            parts.queryItems=[URLQueryItem(name:"q",value:String(query.prefix(64)))]
        }
        if let tail=parts.percentEncodedQuery { path += "?" + tail.replacingOccurrences(of:"+",with:"%2B") }
        let result:T = try await call(account.issuer,path,body,account:account)
        try Task.checkCancellation()
        guard DirectorySession.load()?.token == account.token else { throw DirectoryError.expired }
        return result
    }
    private struct Acknowledged: Decodable {}
    static func writeCommunity(_ resource: CommunityResource, issuer: String?, body: [String:Any]) async throws {
        let _:Acknowledged = try await community(resource,issuer:issuer,body:body)
    }
}
