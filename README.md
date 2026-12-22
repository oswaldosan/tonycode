# tonycode

App nativa y ligera (Rust + egui, sin navegador embebido) para organizar proyectos y correr sesiones de Claude Code con varias cuentas.

## Instalar (macOS)

```bash
unzip tonycode.zip && cd tonycode
./install.sh
```

El script instala Rust si no lo tienes, compila en modo release y crea `~/Applications/tonycode.app`.
Para actualizar después de cambios: vuelve a correr `./install.sh`.

## Qué hace

- **Barra lateral:** cada proyecto tiene una flechita para mostrar u ocultar sus chats. Por defecto quedan expandidos el proyecto actual y los que tienen chats abiertos o algo pendiente; en `···` junto a PROYECTOS puedes expandir todos, colapsar todos o volver al modo automático.
- **Proyectos en grupos** (Trabajo, Freelance, Personal...). `+ proyecto` abre el selector de carpeta. Flechas para reordenar; clic derecho para cambiar la cuenta, mover a otro grupo o quitar.
- **Varios chats por proyecto.** Cada chat es una sesión real de `claude` en una terminal integrada. Clic derecho en un chat: renombrar, reiniciar, detener, eliminar.
- **Cuenta Claude por proyecto** (`work` / `personal`): se lanza con `CLAUDE_CONFIG_DIR=~/.claude-work` o `~/.claude-personal`. Arriba a la derecha eliges la cuenta por defecto para proyectos nuevos.
- **Sesiones que sobreviven:** las terminales corren en un proceso aparte (`tonycode daemon`). Si cierras la app o se actualiza, Claude sigue trabajando y al abrir de nuevo se reconecta con la pantalla tal como estaba. Si el daemon no corre (por ejemplo tras reiniciar la Mac), cada chat se retoma con `claude --resume <id>`.
- **Estado exacto:** tonycode le pasa a cada sesión hooks de Claude Code (`UserPromptSubmit`, `PostToolUse`, `Stop`, `Notification`), así sabe con certeza cuándo está trabajando, cuándo terminó y cuándo pide permiso.
- **Íconos:** clic derecho en un proyecto o bot → **Ícono...**. Puedes elegir uno de los robots de tonycode (bueno, malo, oscuro con ojos rojos, adorable, visor, cíclope, dormilón, jefe) en 9 colores y con iniciales, o una imagen propia (logo de la empresa o del app). Los proyectos sin ícono detectan solos su favicon o ícono del app (png, ico, jpg, webp; Next.js, Expo, iOS, Android, WordPress).
- **Terminal general:** botón **Terminal** en la barra de abajo (o Ctrl+` / Cmd+J) abre un shell en un panel inferior, en cualquier vista (también con un bot). "Ir a la carpeta actual" hace `cd` a la carpeta del chat o bot que estás viendo. Al ocultarla sigue corriendo.
- **Editar bot:** clic derecho en un bot → **Editar bot** para cambiar nombre, cuenta, proyectos a los que delega, worktree y permisos. Aplica al instante (`./tc projects` ya ve la lista nueva).
- **Shell por proyecto:** `▾` junto a `+ Chat` → `+ Shell` abre una terminal normal en la carpeta del proyecto (aparece como `$ Shell`).
- **Worktree por chat** (`▾` junto a `+ Chat` → "Chats nuevos con worktree propio"): crea la rama `tonycode/chat-N-xxxx` en `~/.tonycode/worktrees/<proyecto>/`.
- **PR del worktree:** botón `PR` en chats con rama propia: subir la rama y crear el PR (`gh pr create --fill`), ver su estado (abierto, mergeado), abrirlo en el navegador y **Limpiar worktree y rama** cuando ya terminaste.
- **Sub agentes:** se leen del archivo de sesión de Claude (llamadas a Task/Agent) y se muestran bajo el chat y en la franja superior.
- **Te necesita:** detecta cuando Claude pide permiso o termina en un chat que no estás viendo. Lo marca en la barra lateral y manda una notificación de macOS si la app no está al frente.
- **Archivos:** panel con navegador y editor simple (Cmd+S guarda).
- **Cambios:** `git diff` del chat, con Commit y Revertir (pide confirmación).
- **GitHub:** abajo a la derecha. Lee los hosts de `~/.ssh/config` con `HostName github.com`. Al elegir uno, aplica `git config core.sshCommand "ssh -i <llave> -o IdentitiesOnly=yes"` en el repo del proyecto y lo recuerda por proyecto.

## Bots líderes

Un bot es una sesión de Claude que coordina tus proyectos. Le das tickets ("tenemos DNG-2395, DNG-2400 y DNG-2410") y él decide a qué repo va cada uno y los delega.

- **Crear:** `+ bot` en la barra lateral. Eliges nombre, cuenta de Claude (work o personal), a qué proyectos puede delegar, si cada tarea va en su propio worktree y si puede responder prompts de permiso (apagado por defecto).
- **Cómo delega:** el bot trabaja en `~/.tonycode/bots/<id>/`, con un `CLAUDE.md` que lista tus proyectos y un comando `./tc`:
  - `./tc projects` lista los proyectos que puede usar.
  - `./tc delegate <proyecto> --title "DNG-2395: ..." --prompt "..."` crea un chat en ese proyecto, con su rama, y lo arranca con ese prompt.
  - `./tc status` muestra el estado de cada tarea (running, idle, needs, exited) y sus últimas líneas.
  - `./tc tail <id>` y `./tc send <id> "mensaje"` sirven para dar seguimiento.
  - `./tc wait [ids] [--timeout s]` espera a que las tareas dejen de trabajar; `./tc diff <id>` muestra los archivos cambiados y el diff para revisar.
- **Cuentas:** el bot usa su propia cuenta. Cada tarea delegada usa la cuenta del proyecto donde corre.
- **Permisos:** si una tarea pide permiso, aparece en Te necesita y el bot no puede aprobarla, salvo que actives "Puede responder prompts de permiso" en ese bot.
- Las tareas aparecen bajo el bot y dentro de su proyecto, marcadas "delegado por <bot>". En la fila del bot ves cuántas tareas tiene, cuántas te necesitan y cuántas están trabajando.

## Actualizaciones

La app guarda el commit con el que se compiló y la carpeta del código. Al abrir y cada 30 minutos hace `git fetch` ahí. Si `master` en el remoto tiene commits nuevos, aparece **Actualización disponible (n)** en la barra de estado: un clic muestra los commits y **Actualizar ahora** hace `git pull`, compila, reinstala y te deja reiniciar.

Para buscar al instante usa el menú **tonycode ▾ → Buscar actualización** (arriba a la izquierda) o haz clic en la versión de la barra de estado. Si hay cambios, hace `git pull` e instala solo, y se reinicia sola si no tienes sesiones abiertas (si las hay, te pide confirmar; se retoman con --resume).

Flujo: haz cambios donde quieras, `git push` a master, y la app se actualiza sola desde su carpeta de código.

**Builds precompilados:** cada push a master corre las pruebas en GitHub Actions y publica `tonycode-macos-arm64.zip` como prerelease `b-<commit>`. Al actualizar, tonycode baja ese build (segundos) en vez de compilar; si todavía no está listo, compila como antes. Las sesiones abiertas siguen corriendo durante la actualización.

## Diagnóstico

**tonycode ▾ → Diagnóstico:** "Copiar diagnóstico" copia versión, sistema, estado del daemon y el final del log (para pegarlo en un issue). El log está en `~/.tonycode/logs/tonycode.log` e incluye errores y cierres inesperados.

## Atajos

| Atajo | Acción |
|---|---|
| Cmd+K | Buscar proyecto o chat |
| Cmd+T | Nuevo chat en el proyecto actual |
| Cmd+1 … Cmd+9 | Ir al chat 1 a 9 del proyecto actual |
| Cmd+Shift+[ / ] | Chat anterior / siguiente |
| Ctrl+` o Cmd+J | Terminal general (panel abajo) para comandos rápidos |
| Cmd+F | Buscar en la conversación: panel con resultados legibles (clic para ver el mensaje completo y copiarlo; Esc cierra) |
| Cmd+C | Copiar la selección |
| Cmd+clic | Abrir un link en el navegador o un archivo en el editor |
| Cmd+S | Guardar archivo en el editor |
| Cmd+V | Pegar en la terminal |
| Esc | Cerrar panel de GitHub |
| Cmd+. | Detener la voz |
| Seleccionar con el mouse | Copia al portapapeles automáticamente |
| Doble clic / triple clic | Copia la palabra / la línea |
| Rueda o trackpad | Scroll del historial (o se envía a Claude si usa el mouse) |
| Shift+PgUp / Shift+PgDn | Scroll del historial por páginas |
| Ctrl+V o botón **Pegar imagen** | Claude toma la imagen del portapapeles |
| Arrastrar archivos o imágenes | Inserta su ruta para que Claude los adjunte |
| Tildes y ñ (´ + e, ~ + n) | Composición normal de macOS |

El teclado va a la terminal siempre que no estés escribiendo en un campo de texto.

## Terminal

En **tonycode ▾ → Terminal**:

- **Tema:** tonycode, Dracula, Catppuccin Mocha (por defecto), Tokyo Night, One Dark, Nord, Gruvbox Dark, Solarized Dark.
- **Fuente:** automática (usa la mejor instalada: MesloLGS NF de oh-my-zsh/powerlevel10k, JetBrains Mono Nerd Font, JetBrains Mono, SF Mono o Menlo) o la que elijas. Con negrita y cursiva reales.
- **Tamaño** (también Cmd+ / Cmd−), **interlineado** y **cursor** (barra, bloque o subrayado).

Los símbolos de Claude Code (logo, cajas, spinners, ⎿) se dibujan a mano para que siempre se vean alineados.

## Voz

**Dictar (Claude Code nativo):** escribe `/voice tap` una vez en un chat de cada cuenta de Claude. Luego toca Espacio para hablar y otra vez para enviar (o `/voice hold` para mantener Espacio). La primera vez macOS pide permiso de micrófono para tonycode. El idioma del dictado sale del ajuste `language` de Claude (`/config`).

**Respuestas por voz:** en **tonycode ▾ → Voz** activa "Leer un resumen cuando Claude termine" y reinicia los chats abiertos (↻). Desde ahí:

- Cuando Claude termina, tonycode lee en voz alta un resumen corto (Claude cierra cada respuesta con una línea "Resumen:"). Si el chat no es el que estás viendo, empieza con su nombre.
- Si un chat pide permiso, te lo dice.
- **Escuchar** en la barra del chat repite el último resumen; **■ Detener voz** o Cmd+. lo corta.
- Puedes elegir la voz del sistema (por ejemplo Paulina o Mónica) y la velocidad.

Usa los mismos hooks de estado, pasados con `--settings` solo para las sesiones de tonycode; tus archivos de configuración de Claude no se tocan.

## Idioma

Español o inglés desde **tonycode ▾ → Idioma / Language**. Cambia al instante y se guarda. También traduce el comando `./tc` y las instrucciones del bot líder (en inglés el bot trabaja y responde en inglés; reinícialo para que tome el cambio).

## Configuración

Todo vive en `~/.tonycode/tonycode.toml` (se guarda solo). Opciones útiles:

```toml
claude_cmd = "claude"     # ruta o nombre del binario
login_shell = true        # lanza claude vía tu shell (-lic) para heredar PATH de nvm/bun
notify = true             # notificaciones de macOS
lang = "es"               # "es" o "en"
voice_enabled = false     # leer resumen al terminar
voice_name = ""           # vacío = voz predeterminada, o "Paulina", "Mónica"...
voice_rate = 195
term_theme = "Catppuccin Mocha"
term_font = "auto"        # o "MesloLGS NF", "SF Mono", "Menlo"...
term_size = 14.0
term_line = 1.15
term_cursor = "bar"       # bar | block | underline

[[accounts]]              # agrega más cuentas Claude si quieres
name = "work"
config_dir = "~/.claude-work"

[[gh_identities]]         # opcional: user.name / user.email por cuenta de GitHub
host = "github.com-aceable"
user = "oswaldosanchezace"
email = "tu@correo.com"
```

## Limitaciones conocidas (v0.1)

- Reordenar proyectos es con flechas, no con arrastrar.
- "Eliminar chat" conserva el worktree; para borrarlo usa `PR → Limpiar worktree y rama`.
- Los builds precompilados son solo para Apple Silicon; en Intel siempre compila.
- Los hooks se pasan con `--settings`: si tienes hooks propios en esos mismos eventos, Claude Code los combina.
