@project @backplot @validation
Feature: Backplot Header Inference, Single-Fault Project Validation, and Machine Library Drift
  As a CNC Machinist
  I want standalone G-code backplot to infer every cutter shape, stock WCS origin, and rotary axis from header comments, project validation to isolate every setup and operation fault, and load-time drift detection to report specialty tool and 4th-axis machine changes
  So that external G-code verification, pre-post safety checks, and global library resync prompts are dependable

  Scenario Outline: Standalone backplot infers standard cutter shape <cutter> from G-code header comments
    Given an external G-code program with a <cutter> header tool comment
    When I run standalone G-code backplot on the header-annotated program
    Then standalone backplot resolves the <cutter> cutter geometry from header comments
    And standalone backplot reports zero fallback tool warnings

    Examples:
      | cutter        |
      | flat-endmill  |
      | ball-endmill  |
      | bull-nose     |
      | tapered-ball  |
      | chamfer-mill  |
      | twist-drill   |

  Scenario Outline: Standalone backplot infers specialty cutter shape <cutter> from G-code header comments
    Given an external G-code program with a specialty <cutter> header tool comment
    When I run standalone G-code backplot on the header-annotated program
    Then standalone backplot resolves the specialty <cutter> cutter geometry from header comments
    And standalone backplot reports zero fallback tool warnings

    Examples:
      | cutter           |
      | face-mill        |
      | thread-mill      |
      | lollipop-endmill |
      | slot-mill        |
      | dovetail-cutter  |

  Scenario Outline: Standalone backplot infers stock WCS and rotary axis mode <mode> from G-code headers
    Given an external G-code program configured with header stock mode <mode>
    When I run standalone G-code backplot on the header-annotated program
    Then standalone backplot resolves stock and rotary bounds matching <mode>

    Examples:
      | mode                |
      | top-center          |
      | top-front-left      |
      | bottom-back-right   |
      | fusion-offset-block |
      | cylinder-x-header   |
      | b-axis-autofit      |
      | c-axis-autofit      |

  Scenario Outline: Project validation flags single-fault model and setup diagnostic <fault>
    Given a project containing the single setup fault <fault>
    When I validate the single-fault project on disk
    Then project validation reports the <fault> setup diagnostic

    Examples:
      | fault                    |
      | unknown-machine-fallback |
      | modified-model-digest    |
      | missing-model-file       |
      | carryover-self-reference |
      | carryover-missing-source |
      | carryover-forward-order  |
      | datum-pin-missing-fixture|
      | datum-pin-missing-pin    |

  Scenario Outline: Project validation flags single-fault operation and workholding diagnostic <fault>
    Given a project containing the single operation fault <fault>
    When I validate the single-fault project on disk
    Then project validation reports the <fault> operation diagnostic

    Examples:
      | fault                      |
      | rotary-clearance-too-small |
      | rotary-with-3axis-post     |
      | part-role-imported-fixture |
      | safe-rapid-z-exceeds-travel|
      | rest-op-no-preceding       |
      | missing-keepout-fixture    |
      | incompatible-clearing-tool |
      | surface-3d-on-pure-2d      |

  Scenario Outline: Machine library drift detection reports specialty cutter geometry changes on <cutter>
    Given a loaded project whose embedded <cutter> differs from the global tool library
    When I run machine library drift detection on the loaded project
    Then library drift detection reports the modified geometry field on <cutter>

    Examples:
      | cutter           |
      | bull-nose        |
      | tapered-ball     |
      | chamfer-mill     |
      | face-mill        |
      | thread-mill      |
      | lollipop-endmill |
      | slot-mill        |
      | dovetail-cutter  |

  Scenario Outline: Machine library drift detection reports 4th-axis and setup drift for <drift>
    Given a loaded project configured for machine drift case <drift>
    When I run machine library drift detection on the loaded project
    Then library drift detection reports the <drift> drift entry

    Examples:
      | drift                   |
      | rotary-post-profile     |
      | rotary-chuck-diameter   |
      | rotary-chuck-length     |
      | rotary-on-3axis-machine |
      | tool-kind-mismatch      |
