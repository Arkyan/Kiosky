/** Éléments affichables à droite de la barre des tâches. `module` : caché si ce module est désactivé. */
export const DOCK_ITEMS: { id: string; label: string; icon: string; hint: string; module?: string }[] = [
  { id: "projects", label: "Projets", icon: "code", hint: "tes favoris et les derniers ouverts", module: "projects" },
  { id: "docker", label: "Docker", icon: "box", hint: "conteneurs en cours", module: "containers" },
  { id: "ports", label: "Serveurs locaux", icon: "plug", hint: "ports en écoute, à ouvrir dans le navigateur", module: "ports" },
  { id: "ssh", label: "SSH", icon: "key", hint: "serveurs, projets distants et tunnels ouverts", module: "ssh" },
  { id: "cpu", label: "Processeur", icon: "activity", hint: "", module: "monitor" },
  { id: "ram", label: "Mémoire", icon: "activity", hint: "", module: "monitor" },
  { id: "battery", label: "Batterie", icon: "bolt", hint: "masquée sur un PC fixe" },
  { id: "clock", label: "Heure et date", icon: "clock", hint: "clic : centre de contrôle" },
];
