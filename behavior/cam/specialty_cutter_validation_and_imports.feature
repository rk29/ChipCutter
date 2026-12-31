@cam @tools
Feature: Specialty Cutter Validation, Workpiece Material Presets, Thread Tables, and Fusion 360 Imports
  As a CNC Machinist
  I want tool validation to reject every invalid core and specialty cutter dimension, cutter conversion to preserve compatible geometry, workpiece material families and thread tables to compute valid feeds and thread profiles, and Fusion 360 imports and profile calipers to handle every cutter variant
  So that tool library definitions and cutting presets are physically sound across all cutter types

  Scenario Outline: Tool validation rejects core cutter geometry defect <fault>
    Given a candidate cutter configured with core validation defect <fault>
    When I validate the candidate cutter definition
    Then tool validation rejects the core defect <fault>

    Examples:
      | fault                                   |
      | empty-identity                          |
      | zero-flutes                             |
      | flute-exceeds-overall                   |
      | stickout-shorter-than-flutes            |
      | bull-nose-radius-too-large              |
      | chamfer-angle-out-of-range              |
      | chamfer-tip-exceeds-diameter            |
      | face-mill-outside-smaller-than-cutting  |

  Scenario Outline: Tool validation rejects specialty relieved-neck or tapered cutter defect <fault>
    Given a candidate cutter configured with specialty validation defect <fault>
    When I validate the candidate cutter definition
    Then tool validation rejects the specialty defect <fault>

    Examples:
      | fault                           |
      | thread-mill-neck-too-wide       |
      | thread-mill-zero-pitch          |
      | thread-mill-zero-teeth          |
      | thread-mill-invalid-angle       |
      | lollipop-flute-exceeds-sphere   |
      | slot-mill-invalid-corner-radius |
      | dovetail-angle-out-of-range     |
      | tapered-ball-flute-too-short    |

  Scenario Outline: Converting a cutter to <target> preserves compatible dimensions and passes validation
    Given a baseline flat endmill tool for cutter conversion
    When I convert the tool cutter geometry to <target>
    Then the converted <target> tool passes validation with preserved cutting diameter

    Examples:
      | target           |
      | ball-endmill     |
      | bull-nose        |
      | tapered-ball     |
      | chamfer-mill     |
      | face-mill        |
      | thread-mill      |
      | lollipop-endmill |
      | dovetail-cutter  |

  Scenario Outline: Physics-derived cutting presets adapt to <material> workpiece material
    Given a baseline flat endmill tool for material preset derivation
    When I derive cutting parameters for workpiece material <material>
    Then the derived cutting preset for <material> produces finite positive RPM, feedrate, and chipload

    Examples:
      | material         |
      | brass            |
      | mild-steel       |
      | acrylic          |
      | hardwood         |
      | custom-composite |

  Scenario Outline: Thread-table lookup resolves <standard> thread geometry
    Given the built-in thread specification catalog
    When I query the thread catalog for <standard>
    Then the thread catalog result for <standard> matches its nominal diameter and pitch

    Examples:
      | standard                |
      | unc-quarter-20          |
      | unf-ten-32              |
      | metric-fine-m10x1       |
      | hole-diameter-suggestion|

  Scenario Outline: Fusion 360 tool library import handles <variant>
    Given a Fusion 360 tool library payload for <variant>
    When I import the Fusion 360 tool library payload
    Then the Fusion 360 import outcome matches <variant>

    Examples:
      | variant                    |
      | bare-wrapped-json          |
      | bare-array-json            |
      | tapered-ball-mill          |
      | tapered-conical-mill       |
      | spot-drill-omitted-lengths |
      | missing-json-archive-error |

  Scenario Outline: Specialty cutter axial profile caliper classifies zones for <cutter>
    Given a project containing a specialty <cutter> tool
    When I probe the axial profile caliper along the specialty <cutter> tool
    Then the axial profile caliper reports expected cutter zones for <cutter>

    Examples:
      | cutter           |
      | thread-mill      |
      | lollipop-endmill |
      | slot-mill        |
      | dovetail-cutter  |
      | tapered-ball     |
      | face-mill        |
