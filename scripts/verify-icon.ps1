# Read the executable as a resource file. No executable code is loaded.
param([Parameter(Mandatory)][string]$Program)
$ErrorActionPreference='Stop'
if (-not ('KeyWakeIconTest' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
public static class KeyWakeIconTest {
    [DllImport("kernel32", CharSet=CharSet.Unicode)] static extern IntPtr LoadLibraryExW(string path,IntPtr file,uint flags);
    [DllImport("kernel32")] static extern bool FreeLibrary(IntPtr module);
    [DllImport("kernel32")] static extern IntPtr FindResourceW(IntPtr module,IntPtr key,IntPtr type);
    [DllImport("kernel32")] static extern uint SizeofResource(IntPtr module,IntPtr info);
    [DllImport("kernel32")] static extern IntPtr LoadResource(IntPtr module,IntPtr info);
    [DllImport("kernel32")] static extern IntPtr LockResource(IntPtr resource);
    [DllImport("user32")] static extern IntPtr LoadImageW(IntPtr module,IntPtr id,uint kind,int w,int h,uint flags);
    [DllImport("user32")] static extern bool DestroyIcon(IntPtr icon);
    static byte[] Read(IntPtr module,int key,int type) {
        IntPtr info=FindResourceW(module,(IntPtr)key,(IntPtr)type);
        if (info==IntPtr.Zero) throw new InvalidDataException("Missing icon resource");
        byte[] b=new byte[SizeofResource(module,info)];
        Marshal.Copy(LockResource(LoadResource(module,info)),b,0,b.Length);
        return b;
    }
    public static void Verify(string exe,string path) {
        var mod=LoadLibraryExW(exe,IntPtr.Zero,0x22);
        if(mod==IntPtr.Zero) throw new InvalidDataException(exe);
        try{
            var data=File.ReadAllBytes(path);
            var group=Read(mod,101,14);
            int[] sizes={16,20,24,32,40,48,64,96,128,256};
            if(BitConverter.ToUInt16(group,4)!=sizes.Length)throw new InvalidDataException("Wrong icon count");
            for(int i=0;i<sizes.Length;i++){
                int side=sizes[i], dir=6+i*16;
                int len=BitConverter.ToInt32(data,dir+8),offset=BitConverter.ToInt32(data,dir+12);
                var png=Read(mod,BitConverter.ToUInt16(group,6+i*14+12),3);
                if(!png.SequenceEqual(data.Skip(offset).Take(len)) || png[18]*256+png[19]!=side || png[22]*256+png[23]!=side || png[25]!=6)throw new InvalidDataException("Icon mismatch "+side);
                var icon=LoadImageW(mod,(IntPtr)101,1,side,side,0);
                if(icon==IntPtr.Zero)throw new InvalidDataException("Cannot load icon "+side);
                DestroyIcon(icon);
            }
        }finally{FreeLibrary(mod);}
    }
}
'@
}
[KeyWakeIconTest]::Verify((Resolve-Path -LiteralPath $Program).Path,(Resolve-Path "$PSScriptRoot/../launcher/assets/keywake.ico").Path)
Write-Output "OK  KeyWake.exe RT_GROUP_ICON 101 and 10 native RGBA PNG frames"
