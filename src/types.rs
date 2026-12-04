use crate::ast::*;
use std::collections::{HashMap, HashSet};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ty {
    Unknown,
    Void,
    Int,
    Float,
    Bool,
    Str,
    Nullable(Box<Ty>),
    Array(Box<Ty>),
    Hash(Box<Ty>, Box<Ty>),
    Class(String),
    Dynamic,
}

impl Ty {
    pub fn make_nullable(t: Ty) -> Ty {
        match t {
            Ty::Void => Ty::Nullable(Box::new(Ty::Unknown)),
            Ty::Unknown => Ty::Nullable(Box::new(Ty::Unknown)),
            Ty::Dynamic => Ty::Dynamic,
            Ty::Nullable(inner) => Ty::Nullable(inner),
            other => Ty::Nullable(Box::new(other)),
        }
    }

    pub fn unify(&self, other: &Ty) -> Ty {
        match (self, other) {
            (Ty::Unknown, t) | (t, Ty::Unknown) => t.clone(),
            (a, b) if a == b => a.clone(),
            (Ty::Dynamic, _) | (_, Ty::Dynamic) => Ty::Dynamic,

            (Ty::Void, Ty::Nullable(inner)) | (Ty::Nullable(inner), Ty::Void) => {
                Ty::Nullable(inner.clone())
            }
            (Ty::Void, t) | (t, Ty::Void) => Ty::make_nullable(t.clone()),

            (Ty::Nullable(a), Ty::Nullable(b)) => {
                let u = a.unify(b);
                Ty::make_nullable(u)
            }
            (Ty::Nullable(a), b) | (b, Ty::Nullable(a)) => {
                let u = a.unify(b);
                Ty::make_nullable(u)
            }

            (Ty::Array(ea), Ty::Array(eb)) => Ty::Array(Box::new(ea.unify(eb))),
            (Ty::Hash(ka, va), Ty::Hash(kb, vb)) => {
                Ty::Hash(Box::new(ka.unify(kb)), Box::new(va.unify(vb)))
            }
            _ => Ty::Dynamic,
        }
    }

    pub fn finalize(&self) -> Ty {
        match self {
            Ty::Unknown => Ty::Dynamic,
            Ty::Nullable(inner) => match inner.as_ref() {
                Ty::Unknown | Ty::Void | Ty::Dynamic => Ty::Dynamic,
                other => {
                    let f = other.finalize();
                    if f == Ty::Dynamic {
                        Ty::Dynamic
                    } else {
                        Ty::Nullable(Box::new(f))
                    }
                }
            },
            Ty::Array(inner) => Ty::Array(Box::new(inner.finalize())),
            Ty::Hash(k, v) => Ty::Hash(Box::new(k.finalize()), Box::new(v.finalize())),
            other => other.clone(),
        }
    }

    pub fn finalize_ret(&self) -> Ty {
        match self {
            Ty::Unknown => Ty::Void,
            other => other.finalize(),
        }
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Ty::Unknown => write!(f, "?"),
            Ty::Void => write!(f, "Nil"),
            Ty::Int => write!(f, "Int(i64)"),
            Ty::Float => write!(f, "Float(f64)"),
            Ty::Bool => write!(f, "Bool"),
            Ty::Str => write!(f, "String"),
            Ty::Nullable(inner) => write!(f, "{}?", inner),
            Ty::Array(inner) => write!(f, "Array<{}>", inner),
            Ty::Hash(k, v) => write!(f, "Hash<{}, {}>", k, v),
            Ty::Class(c) => write!(f, "{}", c),
            Ty::Dynamic => write!(f, "Dynamic"),
        }
    }
}

/// Computes the Ruby result type of short-circuit `&&` / `||`.
/// In Ruby, ONLY `false` and `nil` are falsy; `0`, `0.0`, `""`, `[]`, `{}`, and objects are always truthy.
pub fn logical_result_ty(op: BinOp, lhs: &Ty, rhs: &Ty) -> Ty {
    match lhs {
        Ty::Int | Ty::Float | Ty::Str | Ty::Array(_) | Ty::Hash(_, _) | Ty::Class(_) => {
            if op == BinOp::And {
                rhs.clone()
            } else {
                lhs.clone()
            }
        }
        Ty::Void => {
            if op == BinOp::And {
                Ty::Void
            } else {
                rhs.clone()
            }
        }
        Ty::Nullable(inner) if op == BinOp::Or => inner.unify(rhs),
        Ty::Unknown => Ty::Unknown,
        Ty::Bool | Ty::Nullable(_) | Ty::Dynamic => lhs.unify(rhs),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FnSig {
    pub params: Vec<Ty>,
    pub locals: HashMap<String, Ty>,
    pub ret: Ty,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassSig {
    pub fields: HashMap<String, Ty>,
    pub methods: HashMap<String, FnSig>,
}

#[derive(Debug, Clone)]
pub struct TypeEnv {
    pub constants: HashMap<String, Ty>,
    pub top_locals: HashMap<String, Ty>,
    pub functions: HashMap<String, FnSig>,
    pub classes: HashMap<String, ClassSig>,
    gap_tainted_keys: HashSet<String>,
}

impl TypeEnv {
    pub fn infer(prog: &Program) -> Self {
        let first = Self::infer_with_taint(prog, HashSet::new());
        let tainted = compute_gap_tainted_keys(prog, &first);
        if tainted.is_empty() {
            first
        } else {
            Self::infer_with_taint(prog, tainted)
        }
    }

    fn apply_slot_taint(&self, key: &str, ty: Ty) -> Ty {
        if self.gap_tainted_keys.contains(key) {
            if let Ty::Array(inner) = ty {
                return Ty::Array(Box::new(Ty::make_nullable(*inner)));
            }
        }
        ty
    }

    fn infer_with_taint(prog: &Program, gap_tainted_keys: HashSet<String>) -> Self {
        let mut env = TypeEnv {
            constants: HashMap::new(),
            top_locals: HashMap::new(),
            functions: HashMap::new(),
            classes: HashMap::new(),
            gap_tainted_keys,
        };

        for f in &prog.functions {
            let mut params = Vec::new();
            let mut locals = HashMap::new();
            for (pname, def_expr) in &f.params {
                let init_ty = def_expr
                    .as_ref()
                    .map(literal_ty_hint)
                    .unwrap_or(Ty::Unknown);
                params.push(init_ty.clone());
                locals.insert(pname.clone(), init_ty);
            }
            env.functions.insert(
                f.name.clone(),
                FnSig {
                    params,
                    locals,
                    ret: Ty::Unknown,
                },
            );
        }

        for cls in &prog.classes {
            let mut fields = HashMap::new();
            for fld in &cls.fields {
                fields.insert(fld.clone(), Ty::Unknown);
            }
            let mut methods = HashMap::new();
            for m in &cls.methods {
                let mut params = Vec::new();
                let mut locals = HashMap::new();
                for (pname, def_expr) in &m.params {
                    let init_ty = def_expr
                        .as_ref()
                        .map(literal_ty_hint)
                        .unwrap_or(Ty::Unknown);
                    params.push(init_ty.clone());
                    locals.insert(pname.clone(), init_ty);
                }
                methods.insert(
                    m.name.clone(),
                    FnSig {
                        params,
                        locals,
                        ret: if m.name == "initialize" || m.name.ends_with('=') {
                            Ty::Void
                        } else {
                            Ty::Unknown
                        },
                    },
                );
            }
            env.classes
                .insert(cls.name.clone(), ClassSig { fields, methods });
        }

        for _pass in 0..16 {
            let snapshot_consts = env.constants.clone();
            let snapshot_top = env.top_locals.clone();
            let snapshot_fns = env.functions.clone();
            let snapshot_cls = env.classes.clone();

            // 1. Top-level statements
            {
                let mut scope = ScopeCtx {
                    scope_prefix: "top".to_string(),
                    ret_key: None,
                    current_class: None,
                    is_top_level: true,
                    locals: env.top_locals.clone(),
                    ret: Ty::Void,
                };
                infer_stmts(&prog.stmts, &mut scope, &mut env);
                env.top_locals = scope.locals;
            }

            // 2. Top-level functions
            for f in &prog.functions {
                let sig = env.functions.get(&f.name).unwrap().clone();
                let mut locals = sig.locals.clone();
                let prefix = format!("fn::{}", f.name);
                for (idx, (pname, _)) in f.params.iter().enumerate() {
                    let key = format!("{}::{}", prefix, pname);
                    let cur = locals.get(pname).cloned().unwrap_or(Ty::Unknown);
                    let merged = env.apply_slot_taint(&key, cur.unify(&sig.params[idx]));
                    locals.insert(pname.clone(), merged);
                }
                let mut scope = ScopeCtx {
                    scope_prefix: prefix.clone(),
                    ret_key: Some(format!("fn_ret::{}", f.name)),
                    current_class: None,
                    is_top_level: false,
                    locals,
                    ret: sig.ret.clone(),
                };
                infer_stmts(&f.body, &mut scope, &mut env);
                let cur_fn_sig = env.functions.get(&f.name).unwrap().clone();
                let mut updated_params = cur_fn_sig.params.clone();
                for (idx, (pname, _)) in f.params.iter().enumerate() {
                    if let Some(lt) = scope.locals.get(pname) {
                        let key = format!("{}::{}", prefix, pname);
                        updated_params[idx] =
                            env.apply_slot_taint(&key, updated_params[idx].unify(lt));
                    }
                }
                let rkey = format!("fn_ret::{}", f.name);
                let updated_ret = env.apply_slot_taint(&rkey, cur_fn_sig.ret.unify(&scope.ret));
                if let Some(target_sig) = env.functions.get_mut(&f.name) {
                    target_sig.params = updated_params;
                    target_sig.locals = scope.locals;
                    target_sig.ret = updated_ret;
                }
            }

            // 3. Classes & methods
            for cls in &prog.classes {
                for m in &cls.methods {
                    let sig = env
                        .classes
                        .get(&cls.name)
                        .unwrap()
                        .methods
                        .get(&m.name)
                        .unwrap()
                        .clone();
                    let mut locals = sig.locals.clone();
                    let prefix = format!("meth::{}::{}", cls.name, m.name);
                    for (idx, (pname, _)) in m.params.iter().enumerate() {
                        let key = format!("{}::{}", prefix, pname);
                        let cur = locals.get(pname).cloned().unwrap_or(Ty::Unknown);
                        let merged = env.apply_slot_taint(&key, cur.unify(&sig.params[idx]));
                        locals.insert(pname.clone(), merged);
                    }
                    let mut scope = ScopeCtx {
                        scope_prefix: prefix.clone(),
                        ret_key: Some(format!("meth_ret::{}::{}", cls.name, m.name)),
                        current_class: Some(cls.name.clone()),
                        is_top_level: false,
                        locals,
                        ret: sig.ret.clone(),
                    };
                    infer_stmts(&m.body, &mut scope, &mut env);
                    let updated_params = {
                        let mut pvec = sig.params.clone();
                        for (idx, (pname, _)) in m.params.iter().enumerate() {
                            if let Some(lt) = scope.locals.get(pname) {
                                let key = format!("{}::{}", prefix, pname);
                                pvec[idx] = env.apply_slot_taint(&key, pvec[idx].unify(lt));
                            }
                        }
                        pvec
                    };
                    let rkey = format!("meth_ret::{}::{}", cls.name, m.name);
                    let updated_ret = if m.name != "initialize" && !m.name.ends_with('=') {
                        env.apply_slot_taint(&rkey, sig.ret.unify(&scope.ret))
                    } else {
                        sig.ret.clone()
                    };
                    if let Some(csig) = env.classes.get_mut(&cls.name) {
                        if let Some(msig) = csig.methods.get_mut(&m.name) {
                            msig.params = updated_params;
                            msig.locals = scope.locals;
                            msig.ret = updated_ret;
                        }
                    }
                }
            }

            if env.constants == snapshot_consts
                && env.top_locals == snapshot_top
                && env.functions == snapshot_fns
                && env.classes == snapshot_cls
            {
                break;
            }
        }

        // Finalize unresolved Unknown types
        for val in env.constants.values_mut() {
            *val = val.finalize();
        }
        for val in env.top_locals.values_mut() {
            *val = val.finalize();
        }
        for sig in env.functions.values_mut() {
            for p in &mut sig.params {
                *p = p.finalize();
            }
            for l in sig.locals.values_mut() {
                *l = l.finalize();
            }
            sig.ret = sig.ret.finalize_ret();
        }
        for csig in env.classes.values_mut() {
            for fld in csig.fields.values_mut() {
                *fld = fld.finalize();
            }
            for msig in csig.methods.values_mut() {
                for p in &mut msig.params {
                    *p = p.finalize();
                }
                for l in msig.locals.values_mut() {
                    *l = l.finalize();
                }
                msig.ret = msig.ret.finalize_ret();
            }
        }

        env
    }

    pub fn expr_ty(
        &self,
        expr: &Expr,
        locals: &HashMap<String, Ty>,
        current_class: Option<&str>,
    ) -> Ty {
        let mut clone_env = self.clone();
        let mut scope = ScopeCtx {
            scope_prefix: String::new(),
            ret_key: None,
            current_class: current_class.map(|s| s.to_string()),
            is_top_level: false,
            locals: locals.clone(),
            ret: Ty::Void,
        };
        infer_expr(expr, &mut scope, &mut clone_env).finalize()
    }
}

struct ScopeCtx {
    scope_prefix: String,
    ret_key: Option<String>,
    current_class: Option<String>,
    is_top_level: bool,
    locals: HashMap<String, Ty>,
    ret: Ty,
}

fn literal_ty_hint(expr: &Expr) -> Ty {
    match expr {
        Expr::Int(_) => Ty::Int,
        Expr::Float(_) => Ty::Float,
        Expr::Bool(_) => Ty::Bool,
        Expr::Str(_) | Expr::Interp(_) => Ty::Str,
        Expr::Nil => Ty::Void,
        _ => Ty::Unknown,
    }
}

fn infer_stmts(stmts: &[Stmt], scope: &mut ScopeCtx, env: &mut TypeEnv) {
    for stmt in stmts {
        match stmt {
            Stmt::Assign { target, value } => {
                let vty = infer_expr(value, scope, env);
                match target {
                    AssignTarget::Var(name) => {
                        if scope.is_top_level && is_constant_name(name) {
                            let key = format!("top::{}", name);
                            let prev = env.constants.get(name).cloned().unwrap_or(Ty::Unknown);
                            let merged = env.apply_slot_taint(&key, prev.unify(&vty));
                            env.constants.insert(name.clone(), merged);
                        } else {
                            let key = format!("{}::{}", scope.scope_prefix, name);
                            let prev = scope.locals.get(name).cloned().unwrap_or(Ty::Unknown);
                            let merged = env.apply_slot_taint(&key, prev.unify(&vty));
                            scope.locals.insert(name.clone(), merged);
                        }
                    }
                    AssignTarget::IVar(ivar) => {
                        if let Some(cname) = &scope.current_class {
                            let key = format!("cls_fld::{}::{}", cname, ivar);
                            let cur = env
                                .classes
                                .get(cname)
                                .and_then(|cs| cs.fields.get(ivar).cloned())
                                .unwrap_or(Ty::Unknown);
                            let merged = env.apply_slot_taint(&key, cur.unify(&vty));
                            if let Some(csig) = env.classes.get_mut(cname) {
                                csig.fields.insert(ivar.clone(), merged);
                            }
                        }
                    }
                    AssignTarget::Index { object, index } => {
                        let ity = infer_expr(index, scope, env);
                        let oty = infer_expr(object, scope, env);
                        let expected_container = if matches!(oty, Ty::Hash(_, _)) {
                            Ty::Hash(Box::new(ity), Box::new(vty))
                        } else {
                            Ty::Array(Box::new(vty))
                        };
                        if let Expr::Var(vname) = object.as_ref() {
                            if scope.is_top_level && is_constant_name(vname) {
                                let key = format!("top::{}", vname);
                                let merged =
                                    env.apply_slot_taint(&key, oty.unify(&expected_container));
                                env.constants.insert(vname.clone(), merged);
                            } else {
                                let key = format!("{}::{}", scope.scope_prefix, vname);
                                let merged =
                                    env.apply_slot_taint(&key, oty.unify(&expected_container));
                                scope.locals.insert(vname.clone(), merged);
                            }
                        } else if let Expr::IVar(ivar) = object.as_ref() {
                            if let Some(cname) = &scope.current_class {
                                let key = format!("cls_fld::{}::{}", cname, ivar);
                                let merged =
                                    env.apply_slot_taint(&key, oty.unify(&expected_container));
                                if let Some(csig) = env.classes.get_mut(cname) {
                                    csig.fields.insert(ivar.clone(), merged);
                                }
                            }
                        }
                    }
                    AssignTarget::Field { object, field } => {
                        let oty = infer_expr(object, scope, env);
                        if let Ty::Class(cname) = oty {
                            let setter = format!("{}=", field);
                            let fkey = format!("cls_fld::{}::{}", cname, field);
                            let cur_f = env
                                .classes
                                .get(&cname)
                                .and_then(|c| c.fields.get(field).cloned())
                                .unwrap_or(Ty::Unknown);
                            let merged_f = env.apply_slot_taint(&fkey, cur_f.unify(&vty));
                            if let Some(csig) = env.classes.get_mut(&cname) {
                                if let Some(msig) = csig.methods.get_mut(&setter) {
                                    if !msig.params.is_empty() {
                                        msig.params[0] = msig.params[0].unify(&vty);
                                    }
                                }
                                if csig.fields.contains_key(field) {
                                    csig.fields.insert(field.clone(), merged_f);
                                }
                            }
                        }
                    }
                }
            }
            Stmt::If {
                cond,
                then_body,
                elsif_branches,
                else_body,
            } => {
                let _ = infer_expr(cond, scope, env);
                infer_stmts(then_body, scope, env);
                for (ec, eb) in elsif_branches {
                    let _ = infer_expr(ec, scope, env);
                    infer_stmts(eb, scope, env);
                }
                infer_stmts(else_body, scope, env);
            }
            Stmt::Case { .. } => unreachable!("Stmt::Case is desugared in parser"),
            Stmt::While { cond, body } => {
                let _ = infer_expr(cond, scope, env);
                infer_stmts(body, scope, env);
            }
            Stmt::ForRange {
                var,
                start,
                end,
                body,
                ..
            } => {
                let sty = infer_expr(start, scope, env);
                let ety = infer_expr(end, scope, env);
                let iter_ty = sty.unify(&ety).unify(&Ty::Int);
                let prev = scope.locals.get(var).cloned().unwrap_or(Ty::Unknown);
                scope.locals.insert(var.clone(), prev.unify(&iter_ty));
                infer_stmts(body, scope, env);
            }
            Stmt::ForEach {
                var,
                collection,
                body,
            } => {
                let cty = infer_expr(collection, scope, env);
                let elem_ty = match cty {
                    Ty::Array(inner) => *inner,
                    Ty::Unknown => Ty::Unknown,
                    _ => Ty::Dynamic,
                };
                let prev = scope.locals.get(var).cloned().unwrap_or(Ty::Unknown);
                scope.locals.insert(var.clone(), prev.unify(&elem_ty));
                infer_stmts(body, scope, env);
            }
            Stmt::Return(Some(expr)) => {
                let rty = infer_expr(expr, scope, env);
                let unified = scope.ret.unify(&rty);
                scope.ret = if let Some(rk) = &scope.ret_key {
                    env.apply_slot_taint(rk, unified)
                } else {
                    unified
                };
            }
            Stmt::Return(None) => {
                scope.ret = scope.ret.unify(&Ty::Void);
            }
            Stmt::Break | Stmt::Next => {}
            Stmt::Expr(expr) => {
                let _ = infer_expr(expr, scope, env);
            }
        }
    }
}

fn numeric_arith_ty(lty: &Ty, rty: &Ty) -> Ty {
    let unwrap_num = |t: &Ty| -> Option<Ty> {
        match t {
            Ty::Int => Some(Ty::Int),
            Ty::Float => Some(Ty::Float),
            Ty::Nullable(inner) if matches!(inner.as_ref(), Ty::Int | Ty::Float) => {
                Some((**inner).clone())
            }
            _ => None,
        }
    };
    if *lty == Ty::Unknown || *rty == Ty::Unknown {
        return Ty::Unknown;
    }
    match (unwrap_num(lty), unwrap_num(rty)) {
        (Some(Ty::Int), Some(Ty::Int)) => Ty::Int,
        (Some(_), Some(_)) => Ty::Float,
        _ => Ty::Dynamic,
    }
}

fn infer_expr(expr: &Expr, scope: &mut ScopeCtx, env: &mut TypeEnv) -> Ty {
    match expr {
        Expr::Int(_) => Ty::Int,
        Expr::Float(_) => Ty::Float,
        Expr::Bool(_) => Ty::Bool,
        Expr::Nil => Ty::Void,
        Expr::Str(_) => Ty::Str,
        Expr::Interp(nodes) => {
            for n in nodes {
                if let InterpNode::Expr(e) = n {
                    let _ = infer_expr(e, scope, env);
                }
            }
            Ty::Str
        }
        Expr::Var(name) => {
            if is_constant_name(name) {
                env.constants.get(name).cloned().unwrap_or(Ty::Unknown)
            } else {
                scope.locals.get(name).cloned().unwrap_or(Ty::Unknown)
            }
        }
        Expr::IVar(ivar) => {
            if let Some(cname) = &scope.current_class {
                if let Some(csig) = env.classes.get(cname) {
                    return csig.fields.get(ivar).cloned().unwrap_or(Ty::Unknown);
                }
            }
            Ty::Dynamic
        }
        Expr::SelfRef => scope
            .current_class
            .as_ref()
            .map(|c| Ty::Class(c.clone()))
            .unwrap_or(Ty::Dynamic),
        Expr::ArrayLit(elems) => {
            let mut ety = Ty::Unknown;
            for e in elems {
                let t = infer_expr(e, scope, env);
                ety = ety.unify(&t);
            }
            Ty::Array(Box::new(ety))
        }
        Expr::ArrayFill { len, value } => {
            let _ = infer_expr(len, scope, env);
            let vty = infer_expr(value, scope, env);
            let elem = if vty == Ty::Void {
                Ty::Nullable(Box::new(Ty::Unknown))
            } else {
                vty
            };
            Ty::Array(Box::new(elem))
        }
        Expr::RangeToArray { start, end, .. } => {
            let _ = infer_expr(start, scope, env);
            let _ = infer_expr(end, scope, env);
            Ty::Array(Box::new(Ty::Int))
        }
        Expr::HashLit(entries) => {
            let mut kty = Ty::Unknown;
            let mut vty = Ty::Unknown;
            for (k, v) in entries {
                let kt = infer_expr(k, scope, env);
                let vt = infer_expr(v, scope, env);
                kty = kty.unify(&kt);
                vty = vty.unify(&vt);
            }
            Ty::Hash(Box::new(kty), Box::new(vty))
        }
        Expr::Unary { op, expr: inner } => {
            let ity = infer_expr(inner, scope, env);
            match op {
                UnOp::Neg => match ity {
                    Ty::Int => Ty::Int,
                    Ty::Float => Ty::Float,
                    Ty::Unknown => Ty::Unknown,
                    _ => Ty::Dynamic,
                },
                UnOp::Not => Ty::Bool,
            }
        }
        Expr::Binary { op, left, right } => {
            let lty = infer_expr(left, scope, env);
            let rty = infer_expr(right, scope, env);
            match op {
                BinOp::Eq | BinOp::NotEq | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    Ty::Bool
                }
                BinOp::And | BinOp::Or => logical_result_ty(*op, &lty, &rty),
                BinOp::Shl => match &lty {
                    Ty::Array(_) => {
                        if let Expr::Var(vname) = left.as_ref() {
                            let key = if scope.is_top_level && is_constant_name(vname) {
                                format!("top::{}", vname)
                            } else {
                                format!("{}::{}", scope.scope_prefix, vname)
                            };
                            let merged =
                                env.apply_slot_taint(&key, lty.unify(&Ty::Array(Box::new(rty))));
                            scope.locals.insert(vname.clone(), merged.clone());
                            merged
                        } else {
                            lty
                        }
                    }
                    Ty::Int => Ty::Int,
                    Ty::Unknown => Ty::Unknown,
                    _ => Ty::Dynamic,
                },
                BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shr => Ty::Int,
                BinOp::Mod => {
                    if lty == Ty::Str {
                        Ty::Str
                    } else {
                        numeric_arith_ty(&lty, &rty)
                    }
                }
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Pow => {
                    if *op == BinOp::Add && lty == Ty::Str && rty == Ty::Str {
                        return Ty::Str;
                    }
                    if *op == BinOp::Add {
                        if let (Ty::Array(ea), Ty::Array(eb)) = (&lty, &rty) {
                            return Ty::Array(Box::new(ea.unify(eb)));
                        }
                    }
                    if *op == BinOp::Mul && lty == Ty::Str && rty == Ty::Int {
                        return Ty::Str;
                    }
                    numeric_arith_ty(&lty, &rty)
                }
            }
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            let _ = infer_expr(cond, scope, env);
            let tty = infer_expr(then_expr, scope, env);
            let ety = infer_expr(else_expr, scope, env);
            tty.unify(&ety)
        }
        Expr::Index { object, index } => {
            let oty = infer_expr(object, scope, env);
            let ity = infer_expr(index, scope, env);
            match oty {
                Ty::Array(inner) => *inner,
                Ty::Hash(kty, vty) => {
                    let merged_hash = Ty::Hash(Box::new(kty.unify(&ity)), vty.clone());
                    if let Expr::Var(vname) = object.as_ref() {
                        if scope.is_top_level && is_constant_name(vname) {
                            env.constants.insert(vname.clone(), merged_hash);
                        } else {
                            scope.locals.insert(vname.clone(), merged_hash);
                        }
                    } else if let Expr::IVar(ivar) = object.as_ref() {
                        if let Some(cname) = &scope.current_class {
                            if let Some(csig) = env.classes.get_mut(cname) {
                                csig.fields.insert(ivar.clone(), merged_hash);
                            }
                        }
                    }
                    Ty::make_nullable(*vty)
                }
                Ty::Str => Ty::Str,
                Ty::Unknown => Ty::Unknown,
                _ => Ty::Dynamic,
            }
        }
        Expr::Call { name, args } => {
            let arg_tys: Vec<Ty> = args.iter().map(|a| infer_expr(a, scope, env)).collect();
            match name.as_str() {
                "puts" | "print" => Ty::Void,
                "p" => match arg_tys.len() {
                    0 => Ty::Void,
                    1 => arg_tys[0].clone(),
                    _ => {
                        let mut ety = Ty::Unknown;
                        for t in &arg_tys {
                            ety = ety.unify(t);
                        }
                        Ty::Array(Box::new(ety))
                    }
                },
                "sprintf" | "format" => Ty::Str,
                _ => {
                    if env.functions.contains_key(name) {
                        let sig = env.functions.get_mut(name).unwrap();
                        for (i, aty) in arg_tys.iter().enumerate() {
                            if i < sig.params.len() {
                                sig.params[i] = sig.params[i].unify(aty);
                            }
                        }
                        sig.ret.clone()
                    } else if let Some(cname) = &scope.current_class {
                        if let Some(csig) = env.classes.get_mut(cname) {
                            if let Some(msig) = csig.methods.get_mut(name) {
                                for (i, aty) in arg_tys.iter().enumerate() {
                                    if i < msig.params.len() {
                                        msig.params[i] = msig.params[i].unify(aty);
                                    }
                                }
                                return msig.ret.clone();
                            }
                        }
                        Ty::Dynamic
                    } else {
                        Ty::Dynamic
                    }
                }
            }
        }
        Expr::MethodCall {
            receiver,
            method,
            args,
        } => {
            let arg_tys: Vec<Ty> = args.iter().map(|a| infer_expr(a, scope, env)).collect();

            if let Expr::Var(cname) = receiver.as_ref() {
                if cname == "Math" {
                    return Ty::Float;
                }
                if cname == "Process" && method == "clock_gettime" {
                    return Ty::Float;
                }
                if method == "new" && env.classes.contains_key(cname) {
                    if let Some(csig) = env.classes.get_mut(cname) {
                        if let Some(init_sig) = csig.methods.get_mut("initialize") {
                            for (i, aty) in arg_tys.iter().enumerate() {
                                if i < init_sig.params.len() {
                                    init_sig.params[i] = init_sig.params[i].unify(aty);
                                }
                            }
                        }
                    }
                    return Ty::Class(cname.clone());
                }
            }

            let rty = infer_expr(receiver, scope, env);
            match (rty.clone(), method.as_str()) {
                (_, "to_i") => Ty::Int,
                (_, "to_f") => Ty::Float,
                (_, "to_s") => Ty::Str,
                (Ty::Array(elem), "to_a") => Ty::Array(elem),
                (Ty::Int, "abs") => Ty::Int,
                (Ty::Float, "abs") | (Ty::Float, "sqrt") => Ty::Float,
                (Ty::Int, "even?") | (Ty::Int, "odd?") => Ty::Bool,
                (Ty::Array(_), "length") | (Ty::Array(_), "size") | (Ty::Array(_), "count") => {
                    Ty::Int
                }
                (Ty::Hash(_, _), "length")
                | (Ty::Hash(_, _), "size")
                | (Ty::Hash(_, _), "count") => Ty::Int,
                (Ty::Str, "length") | (Ty::Str, "size") => Ty::Int,
                (Ty::Array(_), "empty?") | (Ty::Hash(_, _), "empty?") | (Ty::Str, "empty?") => {
                    Ty::Bool
                }
                (Ty::Array(_), "include?") | (Ty::Str, "include?") => Ty::Bool,
                (Ty::Hash(kty, vty), "key?" | "has_key?" | "include?" | "member?") => {
                    if let Some(first_arg) = arg_tys.first() {
                        if let Expr::Var(vname) = receiver.as_ref() {
                            let merged = Ty::Hash(Box::new(kty.unify(first_arg)), vty);
                            if scope.is_top_level && is_constant_name(vname) {
                                env.constants.insert(vname.clone(), merged);
                            } else {
                                scope.locals.insert(vname.clone(), merged);
                            }
                        }
                    }
                    Ty::Bool
                }
                (Ty::Hash(kty, _), "keys") => Ty::Array(kty),
                (Ty::Hash(_, vty), "values") => Ty::Array(vty),
                (Ty::Hash(kty, vty), "fetch") => {
                    if let Some(first_arg) = arg_tys.first() {
                        if let Expr::Var(vname) = receiver.as_ref() {
                            let merged = Ty::Hash(Box::new(kty.unify(first_arg)), vty.clone());
                            if scope.is_top_level && is_constant_name(vname) {
                                env.constants.insert(vname.clone(), merged);
                            } else {
                                scope.locals.insert(vname.clone(), merged);
                            }
                        }
                    }
                    if let Some(def_ty) = arg_tys.get(1) {
                        vty.unify(def_ty)
                    } else {
                        *vty
                    }
                }
                (Ty::Hash(kty, vty), "delete") => {
                    if let Some(first_arg) = arg_tys.first() {
                        if let Expr::Var(vname) = receiver.as_ref() {
                            let merged = Ty::Hash(Box::new(kty.unify(first_arg)), vty.clone());
                            if scope.is_top_level && is_constant_name(vname) {
                                env.constants.insert(vname.clone(), merged);
                            } else {
                                scope.locals.insert(vname.clone(), merged);
                            }
                        }
                    }
                    Ty::make_nullable(*vty)
                }
                (Ty::Array(elem), "first" | "last") => Ty::make_nullable(*elem),
                (Ty::Str, "upcase") | (Ty::Str, "downcase") | (Ty::Str, "reverse") => Ty::Str,
                (Ty::Array(elem), "push") => {
                    if let Some(first_arg) = arg_tys.first() {
                        let merged_elem = elem.unify(first_arg);
                        let raw_arr = Ty::Array(Box::new(merged_elem));
                        if let Expr::Var(vname) = receiver.as_ref() {
                            if scope.is_top_level && is_constant_name(vname) {
                                let key = format!("top::{}", vname);
                                let merged_arr = env.apply_slot_taint(&key, raw_arr);
                                env.constants.insert(vname.clone(), merged_arr.clone());
                                return merged_arr;
                            } else {
                                let key = format!("{}::{}", scope.scope_prefix, vname);
                                let merged_arr = env.apply_slot_taint(&key, raw_arr);
                                scope.locals.insert(vname.clone(), merged_arr.clone());
                                return merged_arr;
                            }
                        }
                        return raw_arr;
                    }
                    Ty::Array(elem)
                }
                (Ty::Array(elem), "pop") | (Ty::Array(elem), "min") | (Ty::Array(elem), "max") => {
                    *elem
                }
                (Ty::Array(elem), "sum") => match *elem {
                    Ty::Float => Ty::Float,
                    Ty::Dynamic => Ty::Dynamic,
                    _ => Ty::Int,
                },
                (Ty::Array(elem), "reverse") => Ty::Array(elem),
                (Ty::Class(cname), mname) => {
                    if let Some(csig) = env.classes.get_mut(&cname) {
                        if let Some(msig) = csig.methods.get_mut(mname) {
                            for (i, aty) in arg_tys.iter().enumerate() {
                                if i < msig.params.len() {
                                    msig.params[i] = msig.params[i].unify(aty);
                                }
                            }
                            return msig.ret.clone();
                        }
                    }
                    Ty::Dynamic
                }
                (Ty::Nullable(inner), mname) => {
                    if let Ty::Class(cname) = *inner {
                        if let Some(csig) = env.classes.get_mut(&cname) {
                            if let Some(msig) = csig.methods.get_mut(mname) {
                                for (i, aty) in arg_tys.iter().enumerate() {
                                    if i < msig.params.len() {
                                        msig.params[i] = msig.params[i].unify(aty);
                                    }
                                }
                                return msig.ret.clone();
                            }
                        }
                    }
                    Ty::Dynamic
                }
                (Ty::Unknown, _) => Ty::Unknown,
                _ => Ty::Dynamic,
            }
        }
        Expr::BlockCall {
            receiver,
            method,
            param,
            body,
            value,
        } => {
            let rty = infer_expr(receiver, scope, env);
            let elem_ty = match rty {
                Ty::Array(inner) => *inner,
                Ty::Unknown => Ty::Unknown,
                _ => Ty::Dynamic,
            };
            let prev = scope.locals.get(param).cloned().unwrap_or(Ty::Unknown);
            scope.locals.insert(param.clone(), prev.unify(&elem_ty));
            infer_stmts(body, scope, env);
            let val_ty = infer_expr(value, scope, env);
            match method.as_str() {
                "map" => Ty::Array(Box::new(val_ty)),
                "select" | "reject" => Ty::Array(Box::new(elem_ty)),
                "count" => Ty::Int,
                "any?" | "all?" => Ty::Bool,
                _ => Ty::Dynamic,
            }
        }
    }
}

// ============================================================================
// Whole-Program Array Alias & Bounds-Safety Analysis (P2-04)
// ============================================================================

struct DisjointSet {
    parent: HashMap<String, String>,
    tainted: HashSet<String>,
    popped: HashSet<String>,
}

impl DisjointSet {
    fn new() -> Self {
        Self {
            parent: HashMap::new(),
            tainted: HashSet::new(),
            popped: HashSet::new(),
        }
    }

    fn ensure(&mut self, k: &str) {
        if !self.parent.contains_key(k) {
            self.parent.insert(k.to_string(), k.to_string());
        }
    }

    fn find(&mut self, k: &str) -> String {
        self.ensure(k);
        let p = self.parent[k].clone();
        if p == k {
            p
        } else {
            let root = self.find(&p);
            self.parent.insert(k.to_string(), root.clone());
            root
        }
    }

    fn union(&mut self, a: &str, b: &str) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent.insert(ra, rb);
        }
    }

    fn mark_tainted(&mut self, k: &str) {
        self.ensure(k);
        self.tainted.insert(k.to_string());
    }

    fn mark_popped(&mut self, k: &str) {
        self.ensure(k);
        self.popped.insert(k.to_string());
    }

    fn build_tainted_set(&mut self) -> HashSet<String> {
        let keys: Vec<String> = self.parent.keys().cloned().collect();
        let mut tainted_roots = HashSet::new();
        for k in &self.tainted.clone() {
            tainted_roots.insert(self.find(k));
        }
        let mut out = HashSet::new();
        for k in keys {
            let r = self.find(&k);
            if tainted_roots.contains(&r) {
                out.insert(k);
            }
        }
        out
    }

    fn is_group_popped(&mut self, k: &str) -> bool {
        let target_r = self.find(k);
        for p in self.popped.clone() {
            if self.find(&p) == target_r {
                return true;
            }
        }
        false
    }
}

struct AliasScope<'a> {
    prefix: String,
    ret_key: Option<String>,
    current_class: Option<&'a str>,
    is_top: bool,
    locals: &'a HashMap<String, Ty>,
}

fn compute_gap_tainted_keys(prog: &Program, env: &TypeEnv) -> HashSet<String> {
    let mut ds = DisjointSet::new();
    let fn_params: HashMap<String, Vec<String>> = prog
        .functions
        .iter()
        .map(|f| {
            (
                f.name.clone(),
                f.params.iter().map(|(p, _)| p.clone()).collect(),
            )
        })
        .collect();
    let mut cls_method_params: HashMap<(String, String), Vec<String>> = HashMap::new();
    for c in &prog.classes {
        for m in &c.methods {
            cls_method_params.insert(
                (c.name.clone(), m.name.clone()),
                m.params.iter().map(|(p, _)| p.clone()).collect(),
            );
        }
    }

    // Pass 1: Build alias graph + record `.pop` calls
    {
        let sc = AliasScope {
            prefix: "top".to_string(),
            ret_key: None,
            current_class: None,
            is_top: true,
            locals: &env.top_locals,
        };
        collect_aliases_stmts(
            &prog.stmts,
            &sc,
            env,
            &fn_params,
            &cls_method_params,
            &mut ds,
        );
    }
    for f in &prog.functions {
        let sc = AliasScope {
            prefix: format!("fn::{}", f.name),
            ret_key: Some(format!("fn_ret::{}", f.name)),
            current_class: None,
            is_top: false,
            locals: &env.functions[&f.name].locals,
        };
        collect_aliases_stmts(&f.body, &sc, env, &fn_params, &cls_method_params, &mut ds);
    }
    for c in &prog.classes {
        for m in &c.methods {
            let sc = AliasScope {
                prefix: format!("meth::{}::{}", c.name, m.name),
                ret_key: Some(format!("meth_ret::{}::{}", c.name, m.name)),
                current_class: Some(&c.name),
                is_top: false,
                locals: &env.classes[&c.name].methods[&m.name].locals,
            };
            collect_aliases_stmts(&m.body, &sc, env, &fn_params, &cls_method_params, &mut ds);
        }
    }

    // Pass 2: Check every indexed write `object[index] = value`; taint unless proven dense
    {
        let sc = AliasScope {
            prefix: "top".to_string(),
            ret_key: None,
            current_class: None,
            is_top: true,
            locals: &env.top_locals,
        };
        check_index_writes_scope(&prog.stmts, &prog.stmts, &sc, &mut Vec::new(), &mut ds);
    }
    for f in &prog.functions {
        let sc = AliasScope {
            prefix: format!("fn::{}", f.name),
            ret_key: Some(format!("fn_ret::{}", f.name)),
            current_class: None,
            is_top: false,
            locals: &env.functions[&f.name].locals,
        };
        check_index_writes_scope(&f.body, &f.body, &sc, &mut Vec::new(), &mut ds);
    }
    for c in &prog.classes {
        for m in &c.methods {
            let sc = AliasScope {
                prefix: format!("meth::{}::{}", c.name, m.name),
                ret_key: Some(format!("meth_ret::{}::{}", c.name, m.name)),
                current_class: Some(&c.name),
                is_top: false,
                locals: &env.classes[&c.name].methods[&m.name].locals,
            };
            check_index_writes_scope(&m.body, &m.body, &sc, &mut Vec::new(), &mut ds);
        }
    }

    ds.build_tainted_set()
}

fn var_slot_key(name: &str, sc: &AliasScope) -> String {
    if sc.is_top && is_constant_name(name) {
        format!("top::{}", name)
    } else if is_constant_name(name) {
        format!("top::{}", name)
    } else {
        format!("{}::{}", sc.prefix, name)
    }
}

fn expr_slot_key(expr: &Expr, sc: &AliasScope, env: &TypeEnv) -> Option<String> {
    match expr {
        Expr::Var(name) => Some(var_slot_key(name, sc)),
        Expr::IVar(ivar) => sc
            .current_class
            .map(|c| format!("cls_fld::{}::{}", c, ivar)),
        Expr::Call { name, .. } => {
            if env.functions.contains_key(name) {
                Some(format!("fn_ret::{}", name))
            } else {
                sc.current_class
                    .map(|c| format!("meth_ret::{}::{}", c, name))
            }
        }
        Expr::MethodCall {
            receiver, method, ..
        } => {
            if let Ty::Class(cname) = env.expr_ty(receiver, sc.locals, sc.current_class) {
                Some(format!("meth_ret::{}::{}", cname, method))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn collect_aliases_stmts(
    stmts: &[Stmt],
    sc: &AliasScope,
    env: &TypeEnv,
    fn_params: &HashMap<String, Vec<String>>,
    cls_method_params: &HashMap<(String, String), Vec<String>>,
    ds: &mut DisjointSet,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Assign { target, value } => {
                collect_aliases_expr(value, sc, env, fn_params, cls_method_params, ds);
                let lhs_key = match target {
                    AssignTarget::Var(v) => Some(var_slot_key(v, sc)),
                    AssignTarget::IVar(iv) => {
                        sc.current_class.map(|c| format!("cls_fld::{}::{}", c, iv))
                    }
                    AssignTarget::Index { object, index } => {
                        collect_aliases_expr(object, sc, env, fn_params, cls_method_params, ds);
                        collect_aliases_expr(index, sc, env, fn_params, cls_method_params, ds);
                        None
                    }
                    AssignTarget::Field { object, field } => {
                        collect_aliases_expr(object, sc, env, fn_params, cls_method_params, ds);
                        if let Ty::Class(cname) = env.expr_ty(object, sc.locals, sc.current_class) {
                            Some(format!("cls_fld::{}::{}", cname, field))
                        } else {
                            None
                        }
                    }
                };
                if let (Some(lk), Some(rk)) = (lhs_key, expr_slot_key(value, sc, env)) {
                    ds.union(&lk, &rk);
                }
            }
            Stmt::If {
                cond,
                then_body,
                elsif_branches,
                else_body,
            } => {
                collect_aliases_expr(cond, sc, env, fn_params, cls_method_params, ds);
                collect_aliases_stmts(then_body, sc, env, fn_params, cls_method_params, ds);
                for (ec, eb) in elsif_branches {
                    collect_aliases_expr(ec, sc, env, fn_params, cls_method_params, ds);
                    collect_aliases_stmts(eb, sc, env, fn_params, cls_method_params, ds);
                }
                collect_aliases_stmts(else_body, sc, env, fn_params, cls_method_params, ds);
            }
            Stmt::Case { .. } => unreachable!("Stmt::Case is desugared in parser"),
            Stmt::While { cond, body } => {
                collect_aliases_expr(cond, sc, env, fn_params, cls_method_params, ds);
                collect_aliases_stmts(body, sc, env, fn_params, cls_method_params, ds);
            }
            Stmt::ForRange {
                start, end, body, ..
            } => {
                collect_aliases_expr(start, sc, env, fn_params, cls_method_params, ds);
                collect_aliases_expr(end, sc, env, fn_params, cls_method_params, ds);
                collect_aliases_stmts(body, sc, env, fn_params, cls_method_params, ds);
            }
            Stmt::ForEach {
                collection, body, ..
            } => {
                collect_aliases_expr(collection, sc, env, fn_params, cls_method_params, ds);
                collect_aliases_stmts(body, sc, env, fn_params, cls_method_params, ds);
            }
            Stmt::Return(Some(e)) => {
                collect_aliases_expr(e, sc, env, fn_params, cls_method_params, ds);
                if let (Some(rk), Some(ek)) = (&sc.ret_key, expr_slot_key(e, sc, env)) {
                    ds.union(rk, &ek);
                }
            }
            Stmt::Expr(e) => {
                collect_aliases_expr(e, sc, env, fn_params, cls_method_params, ds);
            }
            Stmt::Return(None) | Stmt::Break | Stmt::Next => {}
        }
    }
}

fn collect_aliases_expr(
    expr: &Expr,
    sc: &AliasScope,
    env: &TypeEnv,
    fn_params: &HashMap<String, Vec<String>>,
    cls_method_params: &HashMap<(String, String), Vec<String>>,
    ds: &mut DisjointSet,
) {
    match expr {
        Expr::Call { name, args } => {
            for a in args {
                collect_aliases_expr(a, sc, env, fn_params, cls_method_params, ds);
            }
            if let Some(pnames) = fn_params.get(name) {
                for (i, a) in args.iter().enumerate() {
                    if i < pnames.len() {
                        if let Some(ak) = expr_slot_key(a, sc, env) {
                            ds.union(&ak, &format!("fn::{}::{}", name, pnames[i]));
                        }
                    }
                }
            } else if let Some(cname) = sc.current_class {
                if let Some(pnames) = cls_method_params.get(&(cname.to_string(), name.clone())) {
                    for (i, a) in args.iter().enumerate() {
                        if i < pnames.len() {
                            if let Some(ak) = expr_slot_key(a, sc, env) {
                                ds.union(&ak, &format!("meth::{}::{}::{}", cname, name, pnames[i]));
                            }
                        }
                    }
                }
            }
        }
        Expr::MethodCall {
            receiver,
            method,
            args,
        } => {
            collect_aliases_expr(receiver, sc, env, fn_params, cls_method_params, ds);
            for a in args {
                collect_aliases_expr(a, sc, env, fn_params, cls_method_params, ds);
            }
            if method == "pop" {
                if let Some(rk) = expr_slot_key(receiver, sc, env) {
                    ds.mark_popped(&rk);
                }
            }
            if let Expr::Var(cname) = receiver.as_ref() {
                if method == "new" {
                    if let Some(pnames) =
                        cls_method_params.get(&(cname.clone(), "initialize".to_string()))
                    {
                        for (i, a) in args.iter().enumerate() {
                            if i < pnames.len() {
                                if let Some(ak) = expr_slot_key(a, sc, env) {
                                    ds.union(
                                        &ak,
                                        &format!("meth::{}::initialize::{}", cname, pnames[i]),
                                    );
                                }
                            }
                        }
                    }
                    return;
                }
            }
            if let Ty::Class(cname) = env.expr_ty(receiver, sc.locals, sc.current_class) {
                if let Some(pnames) = cls_method_params.get(&(cname.clone(), method.clone())) {
                    for (i, a) in args.iter().enumerate() {
                        if i < pnames.len() {
                            if let Some(ak) = expr_slot_key(a, sc, env) {
                                ds.union(
                                    &ak,
                                    &format!("meth::{}::{}::{}", cname, method, pnames[i]),
                                );
                            }
                        }
                    }
                }
            }
        }
        Expr::ArrayLit(es) => {
            for e in es {
                collect_aliases_expr(e, sc, env, fn_params, cls_method_params, ds);
            }
        }
        Expr::ArrayFill { len, value } => {
            collect_aliases_expr(len, sc, env, fn_params, cls_method_params, ds);
            collect_aliases_expr(value, sc, env, fn_params, cls_method_params, ds);
        }
        Expr::RangeToArray { start, end, .. } => {
            collect_aliases_expr(start, sc, env, fn_params, cls_method_params, ds);
            collect_aliases_expr(end, sc, env, fn_params, cls_method_params, ds);
        }
        Expr::HashLit(entries) => {
            for (k, v) in entries {
                collect_aliases_expr(k, sc, env, fn_params, cls_method_params, ds);
                collect_aliases_expr(v, sc, env, fn_params, cls_method_params, ds);
            }
        }
        Expr::BlockCall {
            receiver,
            body,
            value,
            ..
        } => {
            collect_aliases_expr(receiver, sc, env, fn_params, cls_method_params, ds);
            collect_aliases_stmts(body, sc, env, fn_params, cls_method_params, ds);
            collect_aliases_expr(value, sc, env, fn_params, cls_method_params, ds);
        }
        Expr::Unary { expr: inner, .. } => {
            collect_aliases_expr(inner, sc, env, fn_params, cls_method_params, ds);
        }
        Expr::Binary { left, right, .. } => {
            collect_aliases_expr(left, sc, env, fn_params, cls_method_params, ds);
            collect_aliases_expr(right, sc, env, fn_params, cls_method_params, ds);
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            collect_aliases_expr(cond, sc, env, fn_params, cls_method_params, ds);
            collect_aliases_expr(then_expr, sc, env, fn_params, cls_method_params, ds);
            collect_aliases_expr(else_expr, sc, env, fn_params, cls_method_params, ds);
        }
        Expr::Index { object, index } => {
            collect_aliases_expr(object, sc, env, fn_params, cls_method_params, ds);
            collect_aliases_expr(index, sc, env, fn_params, cls_method_params, ds);
        }
        Expr::Interp(nodes) => {
            for n in nodes {
                if let InterpNode::Expr(e) = n {
                    collect_aliases_expr(e, sc, env, fn_params, cls_method_params, ds);
                }
            }
        }
        _ => {}
    }
}

#[derive(Clone)]
enum ActiveBound {
    /// Inside `for idx in 0...N`
    RangeExclZeroTo { idx_var: String, len_var: String },
    /// Inside `while idx < N` (valid prior to any mutation of `idx` or `N` in the body)
    WhileLt { idx_var: String, len_var: String },
    /// Inside `while idx <= limit` (valid prior to any mutation of `idx` or `limit` in the body)
    WhileLe { idx_var: String, limit_var: String },
    /// Prior numeric comparison `arr[idx] < ...` or `arr[idx] > ...` verified non-nil in-bounds
    ComparedInBounds { arr_var: String, idx_var: String },
}

fn bound_mentions_var(b: &ActiveBound, v: &str) -> bool {
    match b {
        ActiveBound::RangeExclZeroTo { idx_var, len_var }
        | ActiveBound::WhileLt { idx_var, len_var } => idx_var == v || len_var == v,
        ActiveBound::WhileLe { idx_var, limit_var } => idx_var == v || limit_var == v,
        ActiveBound::ComparedInBounds { arr_var, idx_var } => arr_var == v || idx_var == v,
    }
}

fn bound_mutated_in(b: &ActiveBound, stmts: &[Stmt]) -> bool {
    match b {
        ActiveBound::RangeExclZeroTo { idx_var, len_var }
        | ActiveBound::WhileLt { idx_var, len_var } => {
            stmts_assign_var(stmts, idx_var) || stmts_assign_var(stmts, len_var)
        }
        ActiveBound::WhileLe { idx_var, limit_var } => {
            stmts_assign_var(stmts, idx_var) || stmts_assign_var(stmts, limit_var)
        }
        ActiveBound::ComparedInBounds { arr_var, idx_var } => {
            stmts_assign_var(stmts, arr_var) || stmts_assign_var(stmts, idx_var)
        }
    }
}

fn check_index_writes_expr(
    root_stmts: &[Stmt],
    expr: &Expr,
    sc: &AliasScope,
    ds: &mut DisjointSet,
) {
    match expr {
        Expr::BlockCall {
            receiver,
            body,
            value,
            ..
        } => {
            check_index_writes_expr(root_stmts, receiver, sc, ds);
            check_index_writes_scope(root_stmts, body, sc, &mut Vec::new(), ds);
            check_index_writes_expr(root_stmts, value, sc, ds);
        }
        Expr::Binary { left, right, .. } => {
            check_index_writes_expr(root_stmts, left, sc, ds);
            check_index_writes_expr(root_stmts, right, sc, ds);
        }
        Expr::Unary { expr: inner, .. } => check_index_writes_expr(root_stmts, inner, sc, ds),
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            check_index_writes_expr(root_stmts, cond, sc, ds);
            check_index_writes_expr(root_stmts, then_expr, sc, ds);
            check_index_writes_expr(root_stmts, else_expr, sc, ds);
        }
        Expr::Call { args, .. } => {
            for a in args {
                check_index_writes_expr(root_stmts, a, sc, ds);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            check_index_writes_expr(root_stmts, receiver, sc, ds);
            for a in args {
                check_index_writes_expr(root_stmts, a, sc, ds);
            }
        }
        Expr::ArrayLit(es) => {
            for e in es {
                check_index_writes_expr(root_stmts, e, sc, ds);
            }
        }
        Expr::HashLit(entries) => {
            for (k, v) in entries {
                check_index_writes_expr(root_stmts, k, sc, ds);
                check_index_writes_expr(root_stmts, v, sc, ds);
            }
        }
        _ => {}
    }
}

fn check_index_writes_scope(
    root_stmts: &[Stmt],
    stmts: &[Stmt],
    sc: &AliasScope,
    bounds: &mut Vec<ActiveBound>,
    ds: &mut DisjointSet,
) {
    let saved_len = bounds.len();
    for stmt in stmts {
        match stmt {
            Stmt::Assign { target, value } => {
                match target {
                    AssignTarget::Var(v) => {
                        bounds.retain(|b| !bound_mentions_var(b, v));
                    }
                    AssignTarget::Index { object, index } => {
                        if !is_proven_dense_write(object, index, root_stmts, sc, bounds, ds) {
                            taint_expr_vars(object, sc, ds);
                        }
                    }
                    _ => {}
                }
                check_index_writes_expr(root_stmts, value, sc, ds);
            }
            Stmt::While { cond, body } => {
                let mut loop_bounds: Vec<ActiveBound> = bounds
                    .iter()
                    .filter(|b| !bound_mutated_in(b, body))
                    .cloned()
                    .collect();
                if let Expr::Binary { op, left, right } = cond {
                    if let (Expr::Var(iv), Expr::Var(lv)) = (left.as_ref(), right.as_ref()) {
                        if *op == BinOp::Le {
                            loop_bounds.push(ActiveBound::WhileLe {
                                idx_var: iv.clone(),
                                limit_var: lv.clone(),
                            });
                        } else if *op == BinOp::Lt && sc.locals.get(iv) == Some(&Ty::Int) {
                            loop_bounds.push(ActiveBound::WhileLt {
                                idx_var: iv.clone(),
                                len_var: lv.clone(),
                            });
                        }
                    }
                }
                check_index_writes_scope(root_stmts, body, sc, &mut loop_bounds, ds);
                bounds.retain(|b| !bound_mutated_in(b, body));

                // After `while arr[i] < pivot; i += 1; end`, if the loop exited normally,
                // `arr[i]` just evaluated `<` or `>` without throwing TypeError on `nil`,
                // proving `0 <= i < arr.len()` at this program point!
                if let Some((arr_var, idx_var)) = extract_numeric_array_cmp(cond) {
                    bounds.push(ActiveBound::ComparedInBounds { arr_var, idx_var });
                }
            }
            Stmt::ForRange {
                var,
                start,
                end,
                inclusive: false,
                body,
            } => {
                let mut loop_bounds: Vec<ActiveBound> = bounds
                    .iter()
                    .filter(|b| !bound_mentions_var(b, var) && !bound_mutated_in(b, body))
                    .cloned()
                    .collect();
                if matches!(start, Expr::Int(0)) {
                    if let Expr::Var(lv) = end {
                        if !stmts_assign_var(body, var) {
                            loop_bounds.push(ActiveBound::RangeExclZeroTo {
                                idx_var: var.clone(),
                                len_var: lv.clone(),
                            });
                        }
                    }
                }
                check_index_writes_scope(root_stmts, body, sc, &mut loop_bounds, ds);
                bounds.retain(|b| !bound_mentions_var(b, var) && !bound_mutated_in(b, body));
            }
            Stmt::ForRange { var, body, .. } | Stmt::ForEach { var, body, .. } => {
                let mut loop_bounds: Vec<ActiveBound> = bounds
                    .iter()
                    .filter(|b| !bound_mentions_var(b, var) && !bound_mutated_in(b, body))
                    .cloned()
                    .collect();
                check_index_writes_scope(root_stmts, body, sc, &mut loop_bounds, ds);
                bounds.retain(|b| !bound_mentions_var(b, var) && !bound_mutated_in(b, body));
            }
            Stmt::If {
                cond,
                then_body,
                elsif_branches,
                else_body,
            } => {
                check_index_writes_expr(root_stmts, cond, sc, ds);
                let mut tb = bounds.clone();
                check_index_writes_scope(root_stmts, then_body, sc, &mut tb, ds);
                for (ec, eb) in elsif_branches {
                    check_index_writes_expr(root_stmts, ec, sc, ds);
                    let mut ebb = bounds.clone();
                    check_index_writes_scope(root_stmts, eb, sc, &mut ebb, ds);
                }
                let mut elb = bounds.clone();
                check_index_writes_scope(root_stmts, else_body, sc, &mut elb, ds);
                // Conservative after branching: clear transient bounds and any mutated outer bounds
                bounds.truncate(saved_len);
                bounds.retain(|b| {
                    !bound_mutated_in(b, then_body)
                        && !elsif_branches.iter().any(|(_, eb)| bound_mutated_in(b, eb))
                        && !bound_mutated_in(b, else_body)
                });
            }
            Stmt::Return(Some(e)) | Stmt::Expr(e) => {
                check_index_writes_expr(root_stmts, e, sc, ds);
            }
            _ => {}
        }
    }
    bounds.truncate(saved_len);
}

fn extract_numeric_array_cmp(cond: &Expr) -> Option<(String, String)> {
    if let Expr::Binary { op, left, right } = cond {
        if matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge) {
            if let Expr::Index { object, index } = left.as_ref() {
                if let (Expr::Var(av), Expr::Var(iv)) = (object.as_ref(), index.as_ref()) {
                    return Some((av.clone(), iv.clone()));
                }
            }
            if let Expr::Index { object, index } = right.as_ref() {
                if let (Expr::Var(av), Expr::Var(iv)) = (object.as_ref(), index.as_ref()) {
                    return Some((av.clone(), iv.clone()));
                }
            }
        }
    }
    None
}

fn is_proven_dense_write(
    object: &Expr,
    index: &Expr,
    root_stmts: &[Stmt],
    sc: &AliasScope,
    bounds: &[ActiveBound],
    ds: &mut DisjointSet,
) -> bool {
    let Expr::Var(arr_name) = object else {
        return false;
    };
    let arr_key = var_slot_key(arr_name, sc);
    if ds.is_group_popped(&arr_key) {
        return false;
    }

    // Condition 1: Prior numeric comparison `arr[idx] < ...` proved `idx < arr.len()`
    if let Expr::Var(idx_name) = index {
        if bounds.iter().any(|b| {
            matches!(
                b,
                ActiveBound::ComparedInBounds { arr_var, idx_var }
                    if arr_var == arr_name && idx_var == idx_name
            )
        }) {
            return true;
        }
    }

    // Condition 2: `arr_name` initialized once in `root_stmts` as `Array.new(len_expr, non_nil)`
    let Some(len_expr) = find_unique_array_fill_len(root_stmts, arr_name) else {
        return false;
    };

    // Subcase 2a: `Array.new(N, fill)` with `for idx in 0...N` or `while idx < N`
    if let (Expr::Var(n_var), Expr::Var(idx_var)) = (&len_expr, index) {
        if count_var_assigns(root_stmts, n_var) <= 1
            && !assigned_after_array_fill(root_stmts, arr_name, n_var)
            && bounds.iter().any(|b| {
                matches!(
                    b,
                    ActiveBound::RangeExclZeroTo { idx_var: iv, len_var: lv }
                        | ActiveBound::WhileLt { idx_var: iv, len_var: lv }
                        if iv == idx_var && lv == n_var
                )
            })
        {
            return true;
        }
    }

    // Subcase 2b: `Array.new(limit + 1, fill)` with `0`, `1`, or `while idx <= limit`
    if let Expr::Binary {
        op: BinOp::Add,
        left,
        right,
    } = &len_expr
    {
        if let (Expr::Var(limit_var), Expr::Int(1)) = (left.as_ref(), right.as_ref()) {
            if count_var_assigns(root_stmts, limit_var) <= 1
                && !assigned_after_array_fill(root_stmts, arr_name, limit_var)
            {
                if matches!(index, Expr::Int(0) | Expr::Int(1)) {
                    return true;
                }
                if let Expr::Var(idx_var) = index {
                    if bounds.iter().any(|b| {
                        matches!(
                            b,
                            ActiveBound::WhileLe { idx_var: iv, limit_var: lv }
                                if iv == idx_var && lv == limit_var
                        )
                    }) {
                        return true;
                    }
                }
            }
        }
    }

    false
}

fn assigned_after_array_fill(stmts: &[Stmt], arr_name: &str, target_var: &str) -> bool {
    let mut seen_fill = false;
    for s in stmts {
        if seen_fill {
            if stmts_assign_var(std::slice::from_ref(s), target_var) {
                return true;
            }
        } else if let Stmt::Assign {
            target: AssignTarget::Var(v),
            value: Expr::ArrayFill { .. },
        } = s
        {
            if v == arr_name {
                seen_fill = true;
            }
        }
    }
    false
}

fn find_unique_array_fill_len(stmts: &[Stmt], arr_name: &str) -> Option<Expr> {
    if count_var_assigns(stmts, arr_name) != 1 {
        return None;
    }
    for s in stmts {
        if let Stmt::Assign {
            target: AssignTarget::Var(v),
            value: Expr::ArrayFill { len, value },
        } = s
        {
            if v == arr_name && **value != Expr::Nil {
                return Some((**len).clone());
            }
        }
    }
    None
}

fn count_var_assigns(stmts: &[Stmt], target_var: &str) -> usize {
    let mut n = 0usize;
    for s in stmts {
        match s {
            Stmt::Assign {
                target: AssignTarget::Var(v),
                ..
            } => {
                if v == target_var {
                    n += 1;
                }
            }
            Stmt::If {
                then_body,
                elsif_branches,
                else_body,
                ..
            } => {
                n += count_var_assigns(then_body, target_var);
                for (_, eb) in elsif_branches {
                    n += count_var_assigns(eb, target_var);
                }
                n += count_var_assigns(else_body, target_var);
            }
            Stmt::While { body, .. } | Stmt::ForRange { body, .. } | Stmt::ForEach { body, .. } => {
                n += count_var_assigns(body, target_var);
            }
            _ => {}
        }
    }
    n
}

fn stmts_assign_var(stmts: &[Stmt], var: &str) -> bool {
    count_var_assigns(stmts, var) > 0
}

fn taint_expr_vars(expr: &Expr, sc: &AliasScope, ds: &mut DisjointSet) {
    match expr {
        Expr::Var(v) => ds.mark_tainted(&var_slot_key(v, sc)),
        Expr::IVar(iv) => {
            if let Some(c) = sc.current_class {
                ds.mark_tainted(&format!("cls_fld::{}::{}", c, iv));
            }
        }
        Expr::Index { object, .. } => taint_expr_vars(object, sc, ds),
        Expr::MethodCall { receiver, .. } => taint_expr_vars(receiver, sc, ds),
        _ => {}
    }
}
