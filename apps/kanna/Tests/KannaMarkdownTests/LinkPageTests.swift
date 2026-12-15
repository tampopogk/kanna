import Testing
@testable import KannaMarkdown

struct LinkPageTests {
    @Test func pagesPicturesAndMediaShowAsAPage() {
        for path in ["/d/03-myoko.html", "/d/a.HTM", "/d/pic.svg", "/d/shot.png", "/d/photo.jpeg", "/d/spec.pdf", "/d/clip.mp4"] {
            #expect(MarkdownPaneView.page(path), "\(path)")
        }
    }

    @Test func sourceAndDocsDont() {
        for path in ["/d/main.rs", "/d/notes.txt", "/d/other.md", "/d/Makefile", "/d/data.json"] {
            #expect(!MarkdownPaneView.page(path), "\(path)")
        }
    }
}
