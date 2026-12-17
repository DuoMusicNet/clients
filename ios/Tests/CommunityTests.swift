import Foundation

@main
struct CommunityTests {
    static func main() throws {
        let track = Track(id:"local:secret",title:"Prueba",duration:192,artist:"Sol",album:"Casa",coverUrl:"https://media.example.test")
        let ref = try JSONEncoder().encode(CommunitySong(track:track))
        let encoded = String(decoding:ref,as:UTF8.self)
        precondition(!encoded.contains("secret") && !encoded.contains("https"))
        let matches = try JSONDecoder().decode(CommunityMatches.self, from:Data("""
        {"matches":[
         {"index":2,"state":"exact","choices":[{"track":{"id":"local:a","title":"Luz"},"score":100}]},
         {"index":1,"state":"review","choices":[{"track":{"id":"local:b","title":"Mar"},"score":70}]},
         {"index":0,"state":"likely","choices":[{"track":{"id":"local:a","title":"Luz"},"score":91}]},
         {"index":3,"state":"exact","choices":[{"track":{"id":"other:a","title":"Prohibida"},"score":99}]},
         {"index":4,"state":"exact","choices":[{"track":{"id":"local:c","explicit":true},"score":99}]}
        ]}
        """.utf8))
        let items = try matches.ordered(count:5,access:MusicAccess(sources:["local"],cleanOnly:true))
        precondition(items.map{$0?.id} == ["local:a",nil,"local:a",nil,nil])
        print("Community references, order and permission filtering passed.")
    }
}
