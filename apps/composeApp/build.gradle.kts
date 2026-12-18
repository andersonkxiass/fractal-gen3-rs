// A shortcut so `./gradlew :composeApp:run` starts the desktop app, as in
// single-module Compose projects. The app itself lives in desktopApp and shared.
tasks.register("run") {
    group = "application"
    description = "Runs the desktop app (same as :desktopApp:run)."
    dependsOn(":desktopApp:run")
}
