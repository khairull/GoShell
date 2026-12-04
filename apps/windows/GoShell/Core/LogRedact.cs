using System.Text.RegularExpressions;

namespace GoShell;

/// <summary>
/// Menyamarkan rahasia sebelum teks ditulis ke <c>error.log</c>: token/kunci di query string, header Authorization,
/// dan kredensial di URL (<c>https://user:pass@host</c>). Tanpa ketergantungan UI (bisa diuji unit).
/// </summary>
internal static class LogRedact
{
    private static readonly Regex QueryParam = new(
        @"(?i)([?&;](?:access_token|refresh_token|id_token|token|api[-_]?key|apikey|key|secret|client_secret|password|passwd|pwd|sig|signature|auth|code)=)[^&\s#""']+",
        RegexOptions.Compiled);
    private static readonly Regex AuthHeader = new(@"(?i)\b(Bearer|Basic|Token|Digest)\s+[A-Za-z0-9._~+/=-]{6,}", RegexOptions.Compiled);
    private static readonly Regex UrlCred = new(@"(?i)\b([a-z][a-z0-9+.-]*://)[^/\s:@]+:[^@\s/]+@", RegexOptions.Compiled);

    public static string Apply(string text)
    {
        if (string.IsNullOrEmpty(text)) return text;
        text = QueryParam.Replace(text, "$1***");
        text = AuthHeader.Replace(text, "$1 ***");
        text = UrlCred.Replace(text, "$1***:***@");
        return text;
    }
}
