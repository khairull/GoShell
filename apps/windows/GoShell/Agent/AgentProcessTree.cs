using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace GoShell;

// AGEN-AI — verifikasi bahwa proses yang tersambung ke pipe bridge adalah turunan proses tab Agen AI pemilik token.
// Token per peluncuran ikut tertulis di konfigurasi MCP (untuk Antigravity: berkas global yang juga dibaca IDE-nya),
// jadi token saja tidak cukup sebagai bukti identitas.
internal static class AgentProcessTree
{
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetNamedPipeClientProcessId(SafePipeHandle pipe, out uint clientProcessId);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr CreateToolhelp32Snapshot(uint flags, uint processId);

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    private static extern bool Process32FirstW(IntPtr snapshot, ref PROCESSENTRY32W entry);

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    private static extern bool Process32NextW(IntPtr snapshot, ref PROCESSENTRY32W entry);

    [DllImport("kernel32.dll")]
    private static extern bool CloseHandle(IntPtr handle);

    private const uint TH32CS_SNAPPROCESS = 0x2;

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct PROCESSENTRY32W
    {
        public uint dwSize, cntUsage, th32ProcessID;
        public IntPtr th32DefaultHeapID;
        public uint th32ModuleID, cntThreads, th32ParentProcessID;
        public int pcPriClassBase;
        public uint dwFlags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string szExeFile;
    }

    public static bool TryClientPid(NamedPipeServerStream pipe, out int pid)
    {
        pid = 0;
        try
        {
            if (!GetNamedPipeClientProcessId(pipe.SafePipeHandle, out var p)) return false;
            pid = (int)p;
            return pid > 0;
        }
        catch { return false; }
    }

    /// <summary>
    /// <paramref name="pid"/> adalah <paramref name="root"/> sendiri atau turunannya. Rantai induk dicek dengan waktu mulai
    /// proses agar PID induk yang sudah mati lalu dipakai ulang proses lain tidak dianggap induk.
    /// </summary>
    public static bool IsDescendant(int pid, int root)
    {
        var parents = Snapshot();
        var cur = pid;
        for (var depth = 0; depth < 32; depth++)
        {
            if (cur == root) return true;
            if (!parents.TryGetValue(cur, out var parent) || parent <= 4 || parent == cur) return false;
            if (StartTime(parent) is { } ps && StartTime(cur) is { } cs && ps > cs) return false;
            cur = parent;
        }
        return false;
    }

    private static DateTime? StartTime(int pid)
    {
        try { using var p = Process.GetProcessById(pid); return p.StartTime; }
        catch { return null; }
    }

    private static Dictionary<int, int> Snapshot()
    {
        var map = new Dictionary<int, int>();
        var snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if (snap == IntPtr.Zero || snap == new IntPtr(-1)) return map;
        try
        {
            var e = new PROCESSENTRY32W { dwSize = (uint)Marshal.SizeOf<PROCESSENTRY32W>() };
            if (!Process32FirstW(snap, ref e)) return map;
            do map[(int)e.th32ProcessID] = (int)e.th32ParentProcessID;
            while (Process32NextW(snap, ref e));
        }
        finally { CloseHandle(snap); }
        return map;
    }
}
