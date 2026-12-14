package id.my.elkhair.goshell.shots

/**
 * Penyaring rahasia untuk teks layar terminal yang ikut disimpan di skrinsut (port `SecretRedact.cs` +
 * `LogRedact.cs` GoShell Windows, aturan sama): kunci privat PEM, token berformat khas, pasangan kunci=nilai
 * bernama rahasia, opsi CLI kata sandi, `mysql -p…`, `define()` PHP, `IDENTIFIED BY` SQL, hash crypt(3), token di
 * query string, header Authorization, dan kredensial di URL. Best effort — gambar tetap harus diperiksa pengguna.
 */
object SecretRedact {
    const val MASK = "***"

    private val queryParam = Regex(
        """(?i)([?&;](?:access_token|refresh_token|id_token|token|api[-_]?key|apikey|key|secret|client_secret|password|passwd|pwd|sig|signature|auth|code)=)[^&\s#"']+""",
    )
    private val authHeader = Regex("""(?i)\b(Bearer|Basic|Token|Digest)\s+[A-Za-z0-9._~+/=-]{6,}""")
    private val urlCred = Regex("""(?i)\b([a-z][a-z0-9+.-]*://)[^/\s:@]+:[^@\s/]+@""")

    private val pemKey = Regex(
        """-----BEGIN ((?:[A-Z0-9]+ )*)PRIVATE KEY( BLOCK)?-----[\s\S]*?(?:-----END (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?-----|\z)""",
    )
    private val knownToken = Regex(
        """(?<![A-Za-z0-9_])(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}|glpat-[A-Za-z0-9_-]{20,}|xox[abposr]-[A-Za-z0-9-]{10,}""" +
            """|AIza[0-9A-Za-z_-]{35}|(?:sk|rk|pk)_(?:live|test)_[0-9A-Za-z]{16,}|sk-(?:proj-|ant-|svcacct-|admin-)?[A-Za-z0-9_-]{20,}|npm_[A-Za-z0-9]{36}""" +
            """|(?:AKIA|ASIA|AGPA|AIDA|AROA|ANPA)[0-9A-Z]{16}|eyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}|hf_[A-Za-z0-9]{30,}""" +
            """|SG\.[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{16,}|\d{8,10}:AA[A-Za-z0-9_-]{33})(?![A-Za-z0-9_])""",
    )
    private const val SECRET_KEY =
        """(?:passw(?:or)?d|passwd|passphrase|(?<=[_.-])pwd(?![A-Za-z])|secret|token|api[_-]?key|apikey|access[_-]?key|private[_-]?key|auth[_-]?(?:key|token)|credentials?|client[_-]?secret|dsn)"""
    private val keyValue = Regex(
        """(?i)((?<![A-Za-z0-9])[A-Za-z0-9_.-]*$SECRET_KEY[A-Za-z0-9_.-]*["']?[ \t]*(?:=>|=|:)[ \t]*)(["']?)(?!\*\*\*)([^\s"'`,;<>]+)""",
    )
    private val cliOption = Regex("""(?i)((?<!\S)--?(?:password|passwd|pass|token|secret|api-key|apikey|auth-token)[ \t]+)(?!-)(?!\*\*\*)(\S+)""")
    private val mysqlP = Regex("""(\b(?:mysql|mysqldump|mysqladmin|mariadb|mariadb-dump)\b[^\n]*?(?<!\S)-p)(?!\*\*\*)([^\s-]\S*)""")
    private val phpDefine = Regex(
        """(?i)(define\s*\(\s*['"][A-Z0-9_]*(?:PASSWORD|PASS|SECRET|KEY|TOKEN|SALT|NONCE)[A-Z0-9_]*['"]\s*,\s*)(['"])[^'"\n]*\2""",
    )
    private val sqlIdentified = Regex("""(?i)(identified\s+(?:with\s+\S+\s+)?by\s+(?:password\s+)?)(['"])[^'"\n]*\2""")
    private val cryptHash = Regex("""\$(?:1|2[abxy]?|5|6|7|y|gy|apr1|argon2(?:id|i|d))\$[^\s:]+""")

    fun apply(input: String?): String {
        if (input.isNullOrEmpty()) return input ?: ""
        var t: String = input
        t = queryParam.replace(t) { it.groupValues[1] + MASK }
        t = authHeader.replace(t) { it.groupValues[1] + " " + MASK }
        t = urlCred.replace(t) { it.groupValues[1] + "$MASK:$MASK@" }
        t = pemKey.replace(t) {
            val k = it.groupValues[1] + "PRIVATE KEY" + it.groupValues[2]
            "-----BEGIN $k----- [disamarkan GoShell] -----END $k-----"
        }
        t = knownToken.replace(t, MASK)
        t = phpDefine.replace(t) { it.groupValues[1] + it.groupValues[2] + MASK + it.groupValues[2] }
        t = sqlIdentified.replace(t) { it.groupValues[1] + it.groupValues[2] + MASK + it.groupValues[2] }
        t = keyValue.replace(t) { it.groupValues[1] + it.groupValues[2] + MASK }
        t = cliOption.replace(t) { it.groupValues[1] + MASK }
        t = mysqlP.replace(t) { it.groupValues[1] + MASK }
        t = cryptHash.replace(t, MASK)
        return t
    }
}
