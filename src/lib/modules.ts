import type { Component } from "svelte";
import ConverterPage from "../pages/ConverterPage.svelte";
import ExpanderPage from "../pages/ExpanderPage.svelte";
import ColorPage from "../pages/ColorPage.svelte";
import MixerPage from "../pages/MixerPage.svelte";
import DockPage from "../pages/DockPage.svelte";
import ProjectsPage from "../pages/ProjectsPage.svelte";
import FoldersPage from "../pages/FoldersPage.svelte";
import EnvPage from "../pages/EnvPage.svelte";
import ContainersPage from "../pages/ContainersPage.svelte";
import SshPage from "../pages/SshPage.svelte";
import DevToolsPage from "../pages/DevToolsPage.svelte";
import MonitorPage from "../pages/MonitorPage.svelte";
import StartupPage from "../pages/StartupPage.svelte";
import CleanerPage from "../pages/CleanerPage.svelte";
import UpdatesPage from "../pages/UpdatesPage.svelte";
import PortsPage from "../pages/PortsPage.svelte";
import LocksPage from "../pages/LocksPage.svelte";
import NetworkPage from "../pages/NetworkPage.svelte";

/**
 * Modules de Kiosky : barre latérale, page affichée et section « Modules » des réglages.
 * Ajouter un module : sa page et une ligne ici, une ligne dans PAGES (search.rs, un test le
 * vérifie), et ses commandes dans src-tauri/src/commands/, déclarées dans main.rs.
 */
export type ModuleInfo = { id: string; label: string; icon: string; group: string; description: string; page: Component };

export const MODULES: ModuleInfo[] = [
  { id: "converter", label: "Convertisseur", icon: "calc", group: "Outils", description: "Calculs et conversions (toujours actif : c'est aussi la palette)", page: ConverterPage },
  { id: "expander", label: "Expanseur de texte", icon: "keyboard", group: "Outils", description: "Déclencheurs remplacés par du texte (coupe le hook clavier)", page: ExpanderPage },
  { id: "color", label: "Pipette", icon: "pipette", group: "Outils", description: "Raccourci, menu de l'icône et historique des couleurs", page: ColorPage },
  { id: "mixer", label: "Volume", icon: "volume", group: "Outils", description: "Volume par application et préréglages", page: MixerPage },
  { id: "dock", label: "Barre des tâches", icon: "dock", group: "Outils", description: "Applications épinglées, fenêtres ouvertes et outils de dev en bas de l'écran", page: DockPage },
  { id: "projects", label: "Projets", icon: "code", group: "Dev", description: "Lanceur de projets, aussi dans la palette", page: ProjectsPage },
  { id: "folders", label: "Dossiers", icon: "folder", group: "Dev", description: "Raccourcis clavier vers les dossiers favoris", page: FoldersPage },
  { id: "env", label: "Variables", icon: "variable", group: "Dev", description: "PATH et variables d'environnement", page: EnvPage },
  { id: "containers", label: "Conteneurs", icon: "box", group: "Dev", description: "WSL et Docker", page: ContainersPage },
  { id: "ssh", label: "SSH", icon: "key", group: "Dev", description: "Serveurs du fichier ~/.ssh/config et clés, aussi dans la palette", page: SshPage },
  { id: "devtools", label: "Outils dev", icon: "terminal", group: "Dev", description: "Node, Python, Rust, Git… installés, leur version et leur emplacement", page: DevToolsPage },
  { id: "monitor", label: "Moniteur", icon: "activity", group: "Système", description: "Graphiques, infobulle et jauge CPU de l'icône", page: MonitorPage },
  { id: "startup", label: "Démarrage", icon: "power", group: "Système", description: "Programmes lancés avec Windows", page: StartupPage },
  { id: "cleaner", label: "Nettoyage", icon: "broom", group: "Système", description: "Fichiers temporaires, caches, node_modules…", page: CleanerPage },
  { id: "updates", label: "Mises à jour", icon: "download", group: "Système", description: "Nouvelles versions des applications installées (winget)", page: UpdatesPage },
  { id: "ports", label: "Ports", icon: "plug", group: "Système", description: "Ports ouverts, et kill 3000 dans la palette", page: PortsPage },
  { id: "locks", label: "Fichiers bloqués", icon: "lock", group: "Système", description: "Quel programme utilise un fichier ou un dossier", page: LocksPage },
  { id: "network", label: "Réseau", icon: "wifi", group: "Système", description: "Adresses IP, DNS, test de débit et fichier hosts", page: NetworkPage },
];

/** Ce que la palette peut chercher (désactivable une par une). */
export const PALETTE_SOURCES: { id: string; label: string; icon: string; description: string }[] = [
  { id: "apps", label: "Applications", icon: "sparkle", description: "Programmes et applis du Microsoft Store" },
  { id: "projects", label: "Projets", icon: "code", description: "Ouvrir un projet dans son éditeur" },
  { id: "folders", label: "Dossiers favoris", icon: "folder", description: "Les dossiers de la page Dossiers" },
  { id: "settings", label: "Paramètres Windows", icon: "settings", description: "Wi-Fi, Bluetooth, affichage, mises à jour…" },
  { id: "tools", label: "Outils système", icon: "terminal", description: "Gestionnaire des tâches, services, registre…" },
  { id: "system", label: "Actions système", icon: "power", description: "Verrouiller, veille, redémarrer, éteindre" },
  { id: "toolbox", label: "Pages de Kiosky", icon: "calc", description: "Ouvrir une page, prendre une couleur" },
  { id: "calc", label: "Calculs et conversions", icon: "calc", description: "2+2, 10 km en miles, 50 eur usd, heures…" },
  { id: "web", label: "Recherche web", icon: "globe", description: "g, yt, gh, mdn… et « Rechercher sur Google »" },
  { id: "shell", label: "Commandes", icon: "terminal", description: ">ipconfig : exécuter une commande PowerShell" },
  { id: "ai", label: "Assistant", icon: "chat", description: "? ta question : une réponse de Claude ou Gemini" },
];
