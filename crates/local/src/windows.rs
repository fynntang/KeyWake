//! Query Windows Search through the in-process ADO provider. No shell or
//! script process is involved. Only the filename property is matched.
use ::windows::{
    Win32::System::{Com::*, Variant::VARIANT},
    core::{BSTR, GUID, PCWSTR, Result, w},
};
use std::path::PathBuf;

fn invoke(
    object: &IDispatch,
    name: PCWSTR,
    flags: DISPATCH_FLAGS,
    args: &mut [VARIANT],
) -> Result<VARIANT> {
    let mut id = 0;
    let mut result = VARIANT::default();
    // Automation uses right-to-left arguments. All calls have at most one.
    let params = DISPPARAMS {
        rgvarg: args.as_mut_ptr(),
        cArgs: args.len() as u32,
        ..Default::default()
    };
    unsafe {
        object.GetIDsOfNames(&GUID::zeroed(), &name, 1, 0, &mut id)?;
        object.Invoke(
            id,
            &GUID::zeroed(),
            0,
            flags,
            &params,
            Some(&mut result),
            None,
            None,
        )?;
    }
    Ok(result)
}
fn get(object: &IDispatch, name: PCWSTR) -> Result<VARIANT> {
    invoke(object, name, DISPATCH_PROPERTYGET, &mut [])
}

fn query(sql: &str) -> Result<Vec<PathBuf>> {
    let conn: IDispatch = unsafe {
        CoCreateInstance(
            &CLSIDFromProgID(w!("ADODB.Connection"))?,
            None,
            CLSCTX_INPROC_SERVER,
        )?
    };
    invoke(
        &conn,
        w!("Open"),
        DISPATCH_METHOD,
        &mut ["Provider=Search.CollatorDSO;Extended Properties='Application=Windows';".into()],
    )?;
    let rows = IDispatch::try_from(&invoke(
        &conn,
        w!("Execute"),
        DISPATCH_METHOD,
        &mut [sql.into()],
    )?)?;
    let fields = IDispatch::try_from(&get(&rows, w!("Fields"))?)?;
    let field = IDispatch::try_from(&invoke(
        &fields,
        w!("Item"),
        DISPATCH_PROPERTYGET,
        &mut [0i32.into()],
    )?)?;
    let mut paths = Vec::new();
    for _ in 0..64 {
        if bool::try_from(&get(&rows, w!("EOF"))?)? {
            break;
        }
        if let Ok(path) = BSTR::try_from(&get(&field, w!("Value"))?) {
            paths.push(PathBuf::from(path.to_string()));
        }
        invoke(&rows, w!("MoveNext"), DISPATCH_METHOD, &mut [])?;
    }
    Ok(paths)
}

pub(super) fn find(q: &str) -> Result<Vec<PathBuf>> {
    if !q.chars().all(|c| c.is_alphanumeric() || " -_.".contains(c)) {
        return Ok(vec![]);
    }
    let sql = format!(
        "SELECT TOP 64 System.ItemPathDisplay FROM SystemIndex WHERE System.FileName LIKE '%{q}%' AND System.ItemUrl LIKE 'file:%'"
    );
    let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let paths = query(&sql);
    if init.is_ok() {
        unsafe { CoUninitialize() }
    }
    paths
}
