package id.my.elkhair.goshell.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import id.my.elkhair.goshell.R

/** Warna merek dari logo neon "#": ungu → magenta → oranye, di atas latar ungu sangat gelap. */
object Brand {
    val Violet = Color(0xFF8B5CF6)
    val VioletLight = Color(0xFFC4B5FD)
    val Magenta = Color(0xFFD946EF)
    val Orange = Color(0xFFFB923C)
    val Bg = Color(0xFF0C0716)
    val Surface = Color(0xFF151024)
    val SurfaceHigh = Color(0xFF1E1733)
    val SurfaceHighest = Color(0xFF2A2145)
    val Outline = Color(0xFF3D3358)
    val Success = Color(0xFF34D399)
    val Warning = Color(0xFFFBBF24)
    val Danger = Color(0xFFF87171)
    val Gradient = Brush.linearGradient(listOf(Violet, Magenta, Orange))
}

private val GoShellColors = darkColorScheme(
    primary = Brand.Violet,
    onPrimary = Color.White,
    primaryContainer = Color(0xFF3B2470),
    onPrimaryContainer = Brand.VioletLight,
    secondary = Brand.Orange,
    onSecondary = Color(0xFF2A1300),
    secondaryContainer = Color(0xFF4A2A12),
    onSecondaryContainer = Color(0xFFFFD7B5),
    tertiary = Brand.Magenta,
    onTertiary = Color.White,
    tertiaryContainer = Color(0xFF4A1B52),
    onTertiaryContainer = Color(0xFFF5C2FF),
    background = Brand.Bg,
    onBackground = Color(0xFFECE7F6),
    surface = Brand.Bg,
    onSurface = Color(0xFFECE7F6),
    surfaceVariant = Brand.SurfaceHigh,
    onSurfaceVariant = Color(0xFFB7ADCF),
    surfaceContainerLowest = Color(0xFF09050F),
    surfaceContainerLow = Brand.Surface,
    surfaceContainer = Brand.Surface,
    surfaceContainerHigh = Brand.SurfaceHigh,
    surfaceContainerHighest = Brand.SurfaceHighest,
    outline = Brand.Outline,
    outlineVariant = Color(0xFF2B2340),
    error = Brand.Danger,
    onError = Color(0xFF2A0707),
)

private val GoShellShapes = Shapes(
    extraSmall = RoundedCornerShape(8.dp),
    small = RoundedCornerShape(12.dp),
    medium = RoundedCornerShape(16.dp),
    large = RoundedCornerShape(22.dp),
    extraLarge = RoundedCornerShape(28.dp),
)

private val base = Typography()
private val GoShellType = base.copy(
    headlineMedium = base.headlineMedium.copy(fontWeight = FontWeight.Bold, letterSpacing = (-0.5).sp),
    titleLarge = base.titleLarge.copy(fontWeight = FontWeight.SemiBold),
    titleMedium = base.titleMedium.copy(fontWeight = FontWeight.SemiBold),
    labelLarge = base.labelLarge.copy(fontWeight = FontWeight.SemiBold),
)

@Composable
fun GoShellTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = GoShellColors, shapes = GoShellShapes, typography = GoShellType, content = content)
}

/** Logo GoShell (neon "#"). */
@Composable
fun Logo(size: Dp, modifier: Modifier = Modifier) {
    Image(painterResource(R.drawable.goshell_logo), contentDescription = "GoShell", modifier = modifier.size(size))
}

/** Judul aplikasi: logo + teks bergradien merek. */
@Composable
fun BrandTitle(text: String = "GoShell") {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Logo(28.dp)
        Spacer(Modifier.width(10.dp))
        Text(text, style = TextStyle(brush = Brand.Gradient, fontSize = 22.sp, fontWeight = FontWeight.Bold))
    }
}

@Composable
fun BackButton(onBack: () -> Unit) {
    IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, contentDescription = "Kembali") }
}

/** Kotak ikon berwarna (avatar host, ikon menu). */
@Composable
fun IconBadge(icon: ImageVector, tint: Color, size: Dp = 40.dp) {
    Box(
        Modifier.size(size).clip(RoundedCornerShape(size / 3.2f)).background(tint.copy(alpha = 0.18f)),
        contentAlignment = Alignment.Center,
    ) { Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(size * 0.55f)) }
}

/** Kartu bagian (Pengaturan, formulir). */
@Composable
fun SectionCard(title: String, icon: ImageVector, tint: Color = Brand.VioletLight, content: @Composable ColumnScope.() -> Unit) {
    Card(
        Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh),
    ) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconBadge(icon, tint, 34.dp)
                Spacer(Modifier.width(12.dp))
                Text(title, style = MaterialTheme.typography.titleMedium)
            }
            content()
        }
    }
}

/** Keadaan kosong yang ramah (ikon + teks). */
@Composable
fun EmptyState(icon: ImageVector, title: String, text: String, modifier: Modifier = Modifier) {
    Column(modifier.fillMaxWidth().padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        IconBadge(icon, Brand.VioletLight, 64.dp)
        Text(title, style = MaterialTheme.typography.titleMedium)
        Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = androidx.compose.ui.text.style.TextAlign.Center)
    }
}
