@simulation @backplot
Feature: Standalone Backplot Extended G-Code Dialects and Comprehensive Fault Diagnostics
  As a CNC Machinist
  I want standalone G-code backplot to interpret vertical-plane arcs, absolute arc centers, spot and chip-break canned cycles, multi-tool changes, and header metadata hints while reporting exact line-numbered diagnostics for every syntax, modal, safety, or file-size fault
  So that complex third-party G-code programs verify deterministically and unsafe or malformed programs are caught before reaching the mill

  Scenario Outline: Standalone backplot simulates <feature> with zero parse diagnostics and zero crashes
    Given an external G-code file exercising <feature>
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then standalone backplot resolves the <feature> dialect geometry with zero parse diagnostics
    And standalone stock simulation removes material along the programmed cutting passes
    And standalone G-code verification reports zero critical crashes or collisions

    Examples:
      | feature                         |
      | vertical-plane-arcs             |
      | absolute-arc-centers            |
      | canned-cycles-with-tool-changes |
      | header-stock-tool-hints         |

  Scenario Outline: Standalone backplot surfaces a <fault> parse diagnostic on line <line>
    Given an external G-code file containing a <fault> parse fault on line <line>
    When I open the external G-code file in standalone backplot mode
    Then the G-code loader reports a <fault> parse diagnostic on line <line>

    Examples:
      | fault             | line |
      | syntax-error      | 2    |
      | unclosed-comment  | 2    |
      | non-finite-number | 2    |
      | unknown-code      | 2    |

  Scenario Outline: Standalone backplot surfaces a <fault> modal safety diagnostic on line <line>
    Given an external G-code file containing a <fault> modal safety fault on line <line>
    When I open the external G-code file in standalone backplot mode
    Then the G-code loader reports a <fault> modal safety diagnostic on line <line>

    Examples:
      | fault               | line |
      | tool-length-offset  | 2    |
      | block-delete        | 2    |
      | wcs-switch          | 2    |
      | spindle-not-running | 2    |
      | invalid-feedrate    | 3    |
      | ambiguous-dwell     | 3    |
      | machine-retract     | 2    |

  Scenario: Standalone backplot rejects an oversized external G-code file with file-size-limit
    Given an oversized external G-code file exceeding the safety size ceiling on disk
    When I attempt to open the oversized external G-code file
    Then opening the oversized external G-code file fails with file-size-limit
