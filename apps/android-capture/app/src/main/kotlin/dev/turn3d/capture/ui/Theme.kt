package dev.turn3d.capture.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

// Blueprint Slate & Drafting Vellum palette (matches the web viewer identity)
val VellumSurface = Color(0xFFEEF2F5)
val VellumElevated = Color(0xFFF7F9FB)
val BlueprintInk = Color(0xFF16202A)
val SlateMuted = Color(0xFF4A5B6C)
val RuleBorder = Color(0xFFCDD6DF)
val CobaltAccent = Color(0xFF1D63B8)
val SurveyorAmber = Color(0xFFD98218)
val StageSlate = Color(0xFF1C232B)

private val DraftingColorScheme = lightColorScheme(
    primary = CobaltAccent,
    onPrimary = Color.White,
    secondary = SurveyorAmber,
    onSecondary = Color.White,
    background = VellumSurface,
    onBackground = BlueprintInk,
    surface = VellumElevated,
    onSurface = BlueprintInk,
    outline = RuleBorder,
)

@Composable
fun Turn3DTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = DraftingColorScheme, content = content)
}
