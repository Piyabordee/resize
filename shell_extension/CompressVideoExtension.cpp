#include <windows.h>
#include <shobjidl.h>
#include <shldisp.h>
#include <shlguid.h>
#include <shlobj.h>
#include <exdisp.h>
#include <shlwapi.h>
#include <cwctype>
#include <string>

#pragma comment(lib, "shlwapi.lib")
#pragma comment(lib, "ole32.lib")
#pragma comment(lib, "oleaut32.lib")
#pragma comment(lib, "shell32.lib")
#pragma comment(lib, "advapi32.lib")

// {D4A8C520-E1C2-4F3E-9B7A-4A8D6C3E5F21}
static const CLSID CLSID_CompressVideo =
    {0xD4A8C520, 0xE1C2, 0x4F3E, {0x9B, 0x7A, 0x4A, 0x8D, 0x6C, 0x3E, 0x5F, 0x21}};

static LONG g_cRef = 0;

static bool HasVideoExtension(const std::wstring& path) {
    const size_t dot = path.find_last_of(L'.');
    const size_t slash = path.find_last_of(L"\\/");
    if (dot == std::wstring::npos || (slash != std::wstring::npos && dot < slash))
        return false;

    std::wstring ext = path.substr(dot);
    for (auto& c : ext)
        c = static_cast<wchar_t>(towlower(c));

    static const wchar_t* kVideoExtensions[] = {
        L".mp4", L".m4v", L".mkv", L".avi", L".mov", L".webm",
        L".wmv", L".flv", L".ts",  L".mts", L".m2ts", L".mpg",
        L".mpeg", L".3gp", L".ogv"
    };
    for (const wchar_t* candidate : kVideoExtensions) {
        if (ext == candidate)
            return true;
    }
    return false;
}

static bool ItemIsVideo(IShellItem* item) {
    if (!item)
        return false;
    LPWSTR pName = NULL;
    bool isVideo = false;
    if (SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH, &pName)) && pName) {
        isVideo = HasVideoExtension(pName);
        CoTaskMemFree(pName);
    }
    return isVideo;
}

static bool AllItemsAreVideos(IShellItemArray* items) {
    if (!items)
        return false;
    DWORD count = 0;
    if (FAILED(items->GetCount(&count)) || count == 0)
        return false;
    for (DWORD i = 0; i < count; ++i) {
        IShellItem* item = NULL;
        if (FAILED(items->GetItemAt(i, &item)) || !item)
            return false;
        const bool isVideo = ItemIsVideo(item);
        item->Release();
        if (!isVideo)
            return false;
    }
    return true;
}


static std::wstring TryAppDir(std::wstring dir) {
    if (dir.empty())
        return L"";
    if (dir.back() != L'\\' && dir.back() != L'/')
        dir += L'\\';
    std::wstring exe = dir + L"BornCompress.exe";
    return GetFileAttributesW(exe.c_str()) != INVALID_FILE_ATTRIBUTES ? exe : L"";
}

// Returns the install directory remembered by the MSI (current- or all-users).
static std::wstring FindRegisteredInstallDir() {
    const HKEY roots[] = { HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER };
    for (HKEY root : roots) {
        HKEY hKey;
        WCHAR path[MAX_PATH] = {};
        DWORD size = sizeof(path);
        if (RegOpenKeyExW(root, L"SOFTWARE\\BornCompress", 0, KEY_READ, &hKey) == ERROR_SUCCESS) {
            bool found = RegQueryValueExW(hKey, L"InstallDir", NULL, NULL, (LPBYTE)path, &size) == ERROR_SUCCESS && path[0];
            RegCloseKey(hKey);
            if (found) {
                std::wstring exe = TryAppDir(path);
                if (!exe.empty())
                    return exe;
            }
        }
    }
    return L"";
}

static std::wstring FindAppExe() {
    std::wstring exe = FindRegisteredInstallDir();
    if (!exe.empty())
        return exe;

    WCHAR local[MAX_PATH] = {};
    if (GetEnvironmentVariableW(L"LOCALAPPDATA", local, MAX_PATH)) {
        exe = TryAppDir(std::wstring(local) + L"\\BornCompress");
        if (!exe.empty())
            return exe;
    }

    return TryAppDir(L"C:\\Program Files\\BornCompress");
}

// Asks the desktop's Explorer process to start the app. This DLL runs in a packaged COM surrogate
// whose children inherit the package identity, and Windows then draws a gray placeholder instead of
// the window icon in the taskbar. A process started by Explorer has no package identity.
static HRESULT LaunchFromExplorer(const std::wstring& exe, const std::wstring& args) {
    IShellWindows* windows = NULL;
    HRESULT hr = CoCreateInstance(CLSID_ShellWindows, NULL, CLSCTX_LOCAL_SERVER, IID_PPV_ARGS(&windows));
    if (FAILED(hr)) return hr;

    VARIANT location, empty;
    VariantInit(&location);
    VariantInit(&empty);
    location.vt = VT_I4;
    location.lVal = CSIDL_DESKTOP;
    long hwnd = 0;
    IDispatch* desktop = NULL;
    IShellBrowser* browser = NULL;
    IShellView* view = NULL;
    IDispatch* background = NULL;
    IShellFolderViewDual* folderView = NULL;
    IDispatch* application = NULL;
    IShellDispatch2* shell = NULL;

    // S_FALSE means there is no desktop window, so check the pointer too.
    hr = windows->FindWindowSW(&location, &empty, SWC_DESKTOP, &hwnd, SWFO_NEEDDISPATCH, &desktop);
    if (SUCCEEDED(hr) && !desktop) hr = E_FAIL;
    if (SUCCEEDED(hr)) hr = IUnknown_QueryService(desktop, SID_STopLevelBrowser, IID_PPV_ARGS(&browser));
    if (SUCCEEDED(hr)) hr = browser->QueryActiveShellView(&view);
    if (SUCCEEDED(hr)) hr = view->GetItemObject(SVGIO_BACKGROUND, IID_PPV_ARGS(&background));
    if (SUCCEEDED(hr)) hr = background->QueryInterface(IID_PPV_ARGS(&folderView));
    if (SUCCEEDED(hr)) hr = folderView->get_Application(&application);
    if (SUCCEEDED(hr)) hr = application->QueryInterface(IID_PPV_ARGS(&shell));
    if (SUCCEEDED(hr)) {
        CoAllowSetForegroundWindow(shell, NULL);
        BSTR file = SysAllocString(exe.c_str());
        VARIANT params, show;
        VariantInit(&params);
        VariantInit(&show);
        params.vt = VT_BSTR;
        params.bstrVal = SysAllocString(args.c_str());
        show.vt = VT_I4;
        show.lVal = SW_SHOWNORMAL;
        hr = file && params.bstrVal ? shell->ShellExecute(file, params, empty, empty, show) : E_OUTOFMEMORY;
        SysFreeString(file);
        VariantClear(&params);
    }

    IUnknown* const held[] = { shell, application, folderView, background, view, browser, desktop, windows };
    for (IUnknown* object : held) {
        if (object) object->Release();
    }
    return hr;
}

class CompressVideoCommand : public IExplorerCommand {
    LONG m_cRef;
public:
    CompressVideoCommand() : m_cRef(1) { InterlockedIncrement(&g_cRef); }
    ~CompressVideoCommand() { InterlockedDecrement(&g_cRef); }

    // IUnknown
    STDMETHODIMP QueryInterface(REFIID riid, void **ppv) {
        if (!ppv) return E_POINTER;
        if (riid == IID_IUnknown || riid == IID_IExplorerCommand) {
            *ppv = static_cast<IExplorerCommand*>(this);
            AddRef();
            return S_OK;
        }
        *ppv = NULL;
        return E_NOINTERFACE;
    }
    STDMETHODIMP_(ULONG) AddRef() { return InterlockedIncrement(&m_cRef); }
    STDMETHODIMP_(ULONG) Release() {
        ULONG c = InterlockedDecrement(&m_cRef);
        if (c == 0) delete this;
        return c;
    }

    // IExplorerCommand
    STDMETHODIMP GetTitle(IShellItemArray*, LPWSTR* ppszName) {
        return SHStrDupW(L"Compress to ~19MB", ppszName);
    }

    STDMETHODIMP GetIcon(IShellItemArray*, LPWSTR* ppszIcon) {
        std::wstring exe = FindAppExe();
        return exe.empty() ? E_FAIL : SHStrDupW(exe.c_str(), ppszIcon);
    }

    STDMETHODIMP GetToolTip(IShellItemArray*, LPWSTR* ppszTip) {
        return SHStrDupW(L"BornCompress: compress a video to ~19MB for Discord", ppszTip);
    }

    STDMETHODIMP GetCanonicalName(GUID* pguid) {
        if (!pguid) return E_POINTER;
        *pguid = CLSID_CompressVideo;
        return S_OK;
    }

    STDMETHODIMP GetState(IShellItemArray* psiArray, BOOL, EXPCMDSTATE* pState) {
        if (!pState) return E_POINTER;
        *pState = AllItemsAreVideos(psiArray) ? ECS_ENABLED : ECS_HIDDEN;
        return S_OK;
    }

    STDMETHODIMP Invoke(IShellItemArray* psiArray, IBindCtx*) {
        if (!psiArray) return S_OK;
        if (!AllItemsAreVideos(psiArray)) return S_OK;
        DWORD count = 0;
        psiArray->GetCount(&count);
        if (count == 0) return S_OK;

        IShellItem* pItem = NULL;
        if (FAILED(psiArray->GetItemAt(0, &pItem)) || !pItem) return S_OK;

        LPWSTR pName = NULL;
        if (SUCCEEDED(pItem->GetDisplayName(SIGDN_FILESYSPATH, &pName)) && pName) {
            std::wstring exe = FindAppExe();
            if (!exe.empty()) {
                std::wstring args = L"\"" + std::wstring(pName) + L"\"";
                if (FAILED(LaunchFromExplorer(exe, args)))
                    ShellExecuteW(NULL, L"open", exe.c_str(), args.c_str(), NULL, SW_SHOWNORMAL);
            }
            CoTaskMemFree(pName);
        }
        pItem->Release();
        return S_OK;
    }

    STDMETHODIMP GetFlags(EXPCMDFLAGS* pFlags) {
        if (!pFlags) return E_POINTER;
        *pFlags = ECF_DEFAULT;
        return S_OK;
    }

    STDMETHODIMP EnumSubCommands(IEnumExplorerCommand**) { return E_NOTIMPL; }
};

class CFactory : public IClassFactory {
    LONG m_cRef;
public:
    CFactory() : m_cRef(1) {}

    STDMETHODIMP QueryInterface(REFIID riid, void **ppv) {
        if (!ppv) return E_POINTER;
        if (riid == IID_IUnknown || riid == IID_IClassFactory) {
            *ppv = static_cast<IClassFactory*>(this);
            AddRef();
            return S_OK;
        }
        *ppv = NULL;
        return E_NOINTERFACE;
    }
    STDMETHODIMP_(ULONG) AddRef() { return InterlockedIncrement(&m_cRef); }
    STDMETHODIMP_(ULONG) Release() {
        ULONG c = InterlockedDecrement(&m_cRef);
        if (c == 0) delete this;
        return c;
    }

    STDMETHODIMP CreateInstance(IUnknown* pOuter, REFIID riid, void** ppv) {
        if (pOuter) return CLASS_E_NOAGGREGATION;
        if (!ppv) return E_POINTER;
        CompressVideoCommand* p = new (std::nothrow) CompressVideoCommand();
        if (!p) return E_OUTOFMEMORY;
        HRESULT hr = p->QueryInterface(riid, ppv);
        p->Release();
        return hr;
    }
    STDMETHODIMP LockServer(BOOL) { return S_OK; }
};

// DLL exports
STDAPI DllGetClassObject(REFCLSID rclsid, REFIID riid, void** ppv) {
    if (rclsid != CLSID_CompressVideo) return CLASS_E_CLASSNOTAVAILABLE;
    if (!ppv) return E_POINTER;
    CFactory* p = new (std::nothrow) CFactory();
    if (!p) return E_OUTOFMEMORY;
    HRESULT hr = p->QueryInterface(riid, ppv);
    p->Release();
    return hr;
}

STDAPI DllCanUnloadNow() {
    return (g_cRef == 0) ? S_OK : S_FALSE;
}

BOOL APIENTRY DllMain(HMODULE hModule, DWORD reason, LPVOID) {
    (void)hModule;
    if (reason == DLL_PROCESS_DETACH && g_cRef != 0) {
        // Cleanup on forced unload
    }
    return TRUE;
}
