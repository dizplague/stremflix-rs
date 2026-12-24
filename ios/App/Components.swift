import SwiftUI

struct Poster: View {
    let url: String?
    let name: String

    var body: some View {
        Color(.secondarySystemBackground)
            .aspectRatio(2 / 3, contentMode: .fit)
            .overlay {
                AsyncImage(url: url.flatMap(URL.init(string:))) { image in
                    image.resizable().scaledToFill()
                } placeholder: {
                    Text(name).font(.caption).multilineTextAlignment(.center).foregroundStyle(.secondary).padding(8)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 8))
    }
}

struct TitleCard: View {
    let title: Title

    var body: some View {
        NavigationLink(value: title) {
            VStack(alignment: .leading, spacing: 6) {
                Poster(url: title.poster, name: title.name)
                Text(title.name).font(.caption).lineLimit(1)
            }
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .ignore)
        .accessibilityAddTraits(.isButton)
        .accessibilityLabel(title.name)
    }
}

/// An empty or failed page.
struct Message: View {
    let icon: String
    let title: String
    let text: String

    var body: some View {
        VStack(spacing: 12) {
            Image(systemName: icon).font(.largeTitle).foregroundStyle(.secondary)
            Text(title).font(.headline)
            Text(text).font(.subheadline).foregroundStyle(.secondary).multilineTextAlignment(.center)
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
