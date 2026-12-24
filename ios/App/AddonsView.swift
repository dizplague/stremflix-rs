import SwiftUI

struct AddonsView: View {
    @EnvironmentObject private var store: Store
    @State private var url = ""
    @State private var adding = false
    @State private var error: String?

    var body: some View {
        NavigationStack {
            List {
                Section {
                    TextField("https://…/manifest.json", text: $url)
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .onSubmit(add)
                        .accessibilityIdentifier("addonURL")
                    Button(action: add) {
                        if adding { ProgressView() } else { Text("Install") }
                    }
                    .disabled(adding || url.trimmingCharacters(in: .whitespaces).isEmpty)
                    if let error { Text(error).font(.footnote).foregroundStyle(.red) }
                } header: {
                    Text("Add an addon")
                } footer: {
                    Text("Paste an addon's manifest link. Stremflix comes with no addons, and only plays what yours provide.")
                }
                Section("Installed") {
                    if store.addons.isEmpty { Text("None yet").foregroundStyle(.secondary) }
                    ForEach(store.addons) { addon in
                        VStack(alignment: .leading, spacing: 4) {
                            Text(addon.name).font(.headline)
                            if let d = addon.description { Text(d).font(.footnote).foregroundStyle(.secondary).lineLimit(3) }
                        }
                        .swipeActions {
                            Button("Remove", role: .destructive) { Task { await store.removeAddon(addon) } }
                        }
                    }
                }
            }
            .navigationTitle("Addons")
        }
    }

    private func add() {
        guard !adding else { return }
        (adding, error) = (true, nil)
        Task {
            do {
                try await store.addAddon(url)
                url = ""
            } catch {
                self.error = error.localizedDescription
            }
            adding = false
        }
    }
}
