# Reglas R8 de Duomusic

# kotlinx.serialization: los modelos se (de)serializan por sus serializadores generados
-keepattributes *Annotation*, InnerClasses, Signature, EnclosingMethod
-keepclassmembers class net.duomusic.app.data.** { *** Companion; }
-keepclasseswithmembers class net.duomusic.app.data.** { kotlinx.serialization.KSerializer serializer(...); }
-keep,includedescriptorclasses class net.duomusic.app.data.**$$serializer { *; }

# Media3 carga por reflexión DashMediaSource.Factory (DefaultMediaSourceFactory); sus reglas de consumidor
# ya lo cubren, se refuerza aquí por seguridad.
-keepclassmembers class androidx.media3.exoplayer.dash.DashMediaSource$Factory { <init>(...); }
-keep class androidx.media3.exoplayer.dash.** { *; }

# Servicio de sesión multimedia y proveedor de ficheros (declarados en el manifiesto)
-keep class net.duomusic.app.player.PlaybackService { *; }

# Dependencias opcionales de OkHttp que no existen en Android
-dontwarn org.conscrypt.**
-dontwarn org.bouncycastle.**
-dontwarn org.openjsse.**
