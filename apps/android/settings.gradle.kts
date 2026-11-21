pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
        // Library terminal Termux (terminal-view/terminal-emulator, Apache 2.0) — dipakai mulai Fase 2
        maven("https://jitpack.io") { content { includeGroup("com.termux.termux-app") } }
    }
}

rootProject.name = "GoShell"
include(":app")
