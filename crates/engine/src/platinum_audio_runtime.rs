    #[test]
    fn validates_sdat_before_reporting_the_archive_ready() {
        assert!(matches!(
            PlatinumAudioRuntime::new(&[], 32_768),
            Err(PlatinumAudioRuntimeError::Sequence(
                AudioSequencePreparationError::Archive(_)
            ))
        ));
    }
}