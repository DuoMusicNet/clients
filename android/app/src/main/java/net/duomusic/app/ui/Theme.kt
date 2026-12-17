package net.duomusic.app.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.background
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.Modifier
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

// Tokens tomados del cliente web
object Palette {
    val AccentSolid = Color(0xFF7C3AED)
    val DarkBg = Color(0xFF08070B); val DarkPanel = Color(0xFF131218); val DarkSurface = Color(0xFF1B1A22)
    val DarkText = Color(0xFFF3F2F7); val DarkMuted = Color(0xFF9A99A8); val DarkAccent = Color(0xFFB49CFF)
    val LightBg = Color(0xFFEBEAF0); val LightPanel = Color(0xFFFFFFFF); val LightSurface = Color(0xFFF4F3F8)
    val LightText = Color(0xFF17161C); val LightMuted = Color(0xFF62616F)
}

/**
 * Esquemas Material 3 con jerarquía tonal completa (contenedores de superficie, contenedores de acento, terciario)
 * derivados del violeta de marca, para que tarjetas, barras y filas se distingan sin recurrir a líneas.
 */
val Dark = darkColorScheme(
    primary = Palette.DarkAccent, onPrimary = Color(0xFF2A0E6B), primaryContainer = Color(0xFF42288A), onPrimaryContainer = Color(0xFFE8DDFF),
    secondary = Color(0xFFCBC0E6), onSecondary = Color(0xFF322B49), secondaryContainer = Color(0xFF3A3354), onSecondaryContainer = Color(0xFFE8DEFF),
    tertiary = Color(0xFFF0B6D2), onTertiary = Color(0xFF4A1F38), tertiaryContainer = Color(0xFF63354F), onTertiaryContainer = Color(0xFFFFD8EA),
    background = Color(0xFF0D0B14), onBackground = Palette.DarkText,
    surface = Color(0xFF0D0B14), onSurface = Palette.DarkText, surfaceVariant = Color(0xFF2B2933), onSurfaceVariant = Color(0xFFC9C5D4),
    surfaceContainerLowest = Color(0xFF09080F), surfaceContainerLow = Color(0xFF15121D), surfaceContainer = Color(0xFF1A1724),
    surfaceContainerHigh = Color(0xFF241F31), surfaceContainerHighest = Color(0xFF2E2840),
    outline = Color(0xFF938F9E), outlineVariant = Color(0xFF47454F), error = Color(0xFFFF8A8A), errorContainer = Color(0xFF5C1F23), onErrorContainer = Color(0xFFFFDAD9),
)
private val Light = lightColorScheme(
    primary = Palette.AccentSolid, onPrimary = Color.White, primaryContainer = Color(0xFFE9DDFF), onPrimaryContainer = Color(0xFF260A63),
    secondary = Color(0xFF625B71), onSecondary = Color.White, secondaryContainer = Color(0xFFE6DEF7), onSecondaryContainer = Color(0xFF1E1830),
    tertiary = Color(0xFF8B3E68), onTertiary = Color.White, tertiaryContainer = Color(0xFFFFD8EA), onTertiaryContainer = Color(0xFF3A0B2A),
    background = Color(0xFFFBF8FF), onBackground = Palette.LightText,
    surface = Color(0xFFFBF8FF), onSurface = Palette.LightText, surfaceVariant = Color(0xFFE7E0EC), onSurfaceVariant = Color(0xFF49454F),
    surfaceContainerLowest = Color.White, surfaceContainerLow = Color(0xFFF5F1FA), surfaceContainer = Color(0xFFEFEAF5),
    surfaceContainerHigh = Color(0xFFE9E4F0), surfaceContainerHighest = Color(0xFFE3DEEA),
    outline = Color(0xFF7A7586), outlineVariant = Color(0xFFCAC4D4), error = Color(0xFFBA1A1A), errorContainer = Color(0xFFFFDAD6), onErrorContainer = Color(0xFF410002),
)

/** Escala tipográfica M3 completa: titulares seguros en peso medio, etiquetas legibles. */
private val Type = Typography(
    displaySmall = TextStyle(fontSize = 36.sp, lineHeight = 44.sp, fontWeight = FontWeight.SemiBold, letterSpacing = (-0.5).sp),
    headlineLarge = TextStyle(fontSize = 32.sp, lineHeight = 40.sp, fontWeight = FontWeight.SemiBold, letterSpacing = (-0.5).sp),
    headlineMedium = TextStyle(fontSize = 24.sp, lineHeight = 32.sp, fontWeight = FontWeight.SemiBold, letterSpacing = (-0.2).sp),
    headlineSmall = TextStyle(fontSize = 22.sp, lineHeight = 28.sp, fontWeight = FontWeight.SemiBold),
    titleLarge = TextStyle(fontSize = 20.sp, lineHeight = 28.sp, fontWeight = FontWeight.SemiBold),
    titleMedium = TextStyle(fontSize = 16.sp, lineHeight = 22.sp, fontWeight = FontWeight.SemiBold, letterSpacing = 0.1.sp),
    titleSmall = TextStyle(fontSize = 14.sp, lineHeight = 20.sp, fontWeight = FontWeight.SemiBold, letterSpacing = 0.1.sp),
    bodyLarge = TextStyle(fontSize = 16.sp, lineHeight = 22.sp, fontWeight = FontWeight.Medium, letterSpacing = 0.15.sp),
    bodyMedium = TextStyle(fontSize = 14.sp, lineHeight = 20.sp, letterSpacing = 0.2.sp),
    bodySmall = TextStyle(fontSize = 12.sp, lineHeight = 16.sp, letterSpacing = 0.3.sp),
    labelLarge = TextStyle(fontSize = 14.sp, lineHeight = 20.sp, fontWeight = FontWeight.SemiBold, letterSpacing = 0.1.sp),
    labelMedium = TextStyle(fontSize = 12.sp, lineHeight = 16.sp, fontWeight = FontWeight.Medium, letterSpacing = 0.5.sp),
)

/** Formas más redondeadas y escalonadas (M3 Expressive): chips y botones pequeños, tarjetas grandes, hojas muy redondas. */
private val Shape = Shapes(
    extraSmall = RoundedCornerShape(8.dp), small = RoundedCornerShape(12.dp), medium = RoundedCornerShape(16.dp),
    large = RoundedCornerShape(24.dp), extraLarge = RoundedCornerShape(32.dp),
)

@Composable
fun DuoTheme(content: @Composable () -> Unit) =
    MaterialTheme(colorScheme = if (isSystemInDarkTheme()) Dark else Light, typography = Type, shapes = Shape, content = content)

/** Degradado de la parte alta de las pantallas principales: violeta de marca que se funde con el fondo. */
@Composable
fun Modifier.duoBackdrop(): Modifier {
    val top = if (isSystemInDarkTheme()) Color(0xFF2B1A5A) else MaterialTheme.colorScheme.primaryContainer
    return this.background(androidx.compose.ui.graphics.Brush.verticalGradient(0f to top.copy(alpha = .5f), .35f to top.copy(alpha = .14f), .7f to Color.Transparent))
}
