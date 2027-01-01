//! Values by their names, in the order they are given: an object in an answer whose names are data (a hand class, an action, a part of an EV).

use serde::{de::Error as _, Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Named<T>(pub Vec<(String, T)>);

impl<T> Named<T> {
    pub fn get(&self, name: &str) -> Option<&T> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, x)| x)
    }

    pub fn iter(&self) -> std::slice::Iter<'_, (String, T)> {
        self.0.iter()
    }
}

impl<T, N: Into<String>> FromIterator<(N, T)> for Named<T> {
    fn from_iter<I: IntoIterator<Item = (N, T)>>(list: I) -> Named<T> {
        Named(list.into_iter().map(|(n, x)| (n.into(), x)).collect())
    }
}

impl<T: Serialize> Serialize for Named<T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(self.iter().map(|(n, x)| (n, x)))
    }
}

impl<'de, T: serde::de::DeserializeOwned> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Named<T>, D::Error> {
        let all = Map::<String, Value>::deserialize(d)?;
        all.into_iter().map(|(n, x)| T::deserialize(x).map(|x| (n, x))).collect::<Result<_, _>>().map(Named).map_err(D::Error::custom)
    }
}
