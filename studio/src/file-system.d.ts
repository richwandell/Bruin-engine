// The parts of the File System Access API that TypeScript's DOM types leave out.

interface FileSystemPermission {
  mode: "read" | "readwrite";
}

interface FileSystemDirectoryHandle {
  requestPermission(descriptor: FileSystemPermission): Promise<PermissionState>;
}

interface Window {
  showDirectoryPicker(options?: {
    id?: string;
    mode?: "read" | "readwrite";
  }): Promise<FileSystemDirectoryHandle>;
}
