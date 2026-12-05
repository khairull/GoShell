using System;
using System.Collections.Generic;
using System.Text.Json;
using System.Text.Json.Nodes;
using GoShell;

/// <summary>
/// Uji model data API Client (format kanonik lintas platform di field vault `api_store_json`).
/// Validasi & migrasi format lama Linux diuji di core Rust (`core/src/api_store.rs`).
/// </summary>
internal static class ApiStoreTests
{
    private static void Eq<T>(T expected, T actual, string what)
    {
        if (!EqualityComparer<T>.Default.Equals(expected, actual))
            throw new Exception($"{what}: diharapkan «{expected}», didapat «{actual}»");
    }

    public static IEnumerable<(string Name, Action Run)> All()
    {
        yield return ("api store: properti tak dikenal (dari Linux/versi baru) tidak hilang saat disimpan ulang", () =>
        {
            const string canonical = """
                {"Requests":[{"Id":"r1","Name":"A","Collection":"K","Method":"GET","Url":"https://a",
                   "Headers":[{"Key":"H","Value":"1","Enabled":true,"RowFuture":7}],"FolderFuture":"x/y"}],
                 "Environments":[{"Id":"e1","Name":"E","Variables":[],"EnvFuture":true}],
                 "ActiveEnvId":"e1","History":[],"RootFuture":{"a":1}}
                """;
            var d = JsonSerializer.Deserialize<ApiStoreData>(canonical)!;
            Eq(1, d.Requests.Count, "jumlah request");
            Eq("K", d.Requests[0].Collection, "koleksi");
            var root = JsonNode.Parse(JsonSerializer.Serialize(d))!;
            Eq("x/y", (string?)root["Requests"]![0]!["FolderFuture"], "properti request");
            Eq(7, (int?)root["Requests"]![0]!["Headers"]![0]!["RowFuture"], "properti header");
            Eq(true, (bool?)root["Environments"]![0]!["EnvFuture"], "properti environment");
            Eq(1, (int?)root["RootFuture"]!["a"], "properti akar");
        });

        yield return ("api store: nama properti kanonik PascalCase tidak berubah", () =>
        {
            var root = JsonNode.Parse(JsonSerializer.Serialize(new ApiStoreData()))!.AsObject();
            foreach (var key in new[] { "Requests", "Environments", "ActiveEnvId", "History" })
                Eq(true, root.ContainsKey(key), $"properti {key}");
        });
    }
}
