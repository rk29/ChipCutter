@simulation @backplot
Feature: Extended G-Code Dialects, Canned Cycles, Lexer Diagnostics, Headers, and Modal Codes
  As a CNC Machinist
  I want standalone G-code backplot to interpret multi-turn helical arcs, preloaded and repeated canned cycles, tape-delimited programs, enriched tool and rotary headers, and extended modal G/M codes while flagging malformed arcs, invalid cycles, unsupported macros, and bad feedrates with line numbers
  So that third-party post-processor output and hand-edited NC files are verified thoroughly before running on a CNC machine

  Scenario: Multi-turn helical P-word arc computes full multi-revolution travel with zero parse diagnostics
    Given a variable "radius" with an arbitrary value between 6 and 12
    And a variable "turns" with an arbitrary integer between 2 and 4
    And an external G-code program with a multi-turn helical arc of radius $radius mm and $turns turns
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot reports zero parse diagnostics
    And standalone backplot cutting travel exceeds $(radius * 6 * turns) mm

  Scenario Outline: Opening external G-code with the <fault> arc fault reports an arc diagnostic on line <line>
    Given an external G-code file containing the <fault> arc diagnostic fault on line <line>
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot reports a <severity> malformed-arc diagnostic for <fault> on line <line>

    Examples:
      | fault                       | severity | line |
      | conflicting-r-and-ijk       | error    | 6    |
      | missing-r-and-ijk           | error    | 6    |
      | zero-arc-radius             | error    | 6    |
      | radius-mismatch-error       | error    | 6    |
      | radius-mismatch-warning     | warning  | 6    |
      | huge-r-wraparound-warning   | warning  | 6    |
      | implicit-full-circle-warn   | warning  | 6    |
      | invalid-p-turns             | error    | 6    |

  Scenario: Canned cycle L0 preload and G91 L3 incremental repeat pattern drill the expected holes with zero parse diagnostics
    Given an external G-code program exercising extended-canned-cycles
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot reports zero parse diagnostics
    And standalone backplot confirms extended-canned-cycles geometry and metadata

  Scenario Outline: Opening external G-code with the <fault> canned-cycle fault reports an error on line <line>
    Given an external G-code file containing the <fault> canned-cycle fault on line <line>
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot reports a canned-cycle error for <fault> on line <line>

    Examples:
      | fault                    | line |
      | missing-z-depth          | 5    |
      | missing-r-plane          | 5    |
      | invalid-l-repeat         | 5    |
      | excessive-l-repeat       | 5    |
      | excessive-peck-count     | 5    |
      | negative-g82-dwell       | 5    |
      | canned-cycle-in-g93      | 6    |
      | canned-cycle-zero-feed   | 5    |

  Scenario: Program with tape delimiters, O-word header, nested comments, and compact words parses with zero diagnostics
    Given an external G-code program exercising tape-and-nested-comments
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot reports zero parse diagnostics
    And standalone backplot confirms tape-and-nested-comments geometry and metadata

  Scenario Outline: Opening external G-code with the <fault> lexer fault reports an error on line <line>
    Given an external G-code file containing the <fault> lexer fault on line <line>
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot reports a lexer error for <fault> on line <line>

    Examples:
      | fault                   | line |
      | macro-variable          | 4    |
      | bracket-expression      | 4    |
      | named-osub              | 4    |
      | numeric-osub            | 4    |
      | unexpected-char         | 4    |
      | missing-word-value      | 4    |
      | trailing-sign-no-digits | 4    |
      | signed-non-finite       | 4    |

  Scenario Outline: Opening external G-code exercising <header_kind> extracts expected header tools, stock, or rotary axis
    Given an external G-code program exercising <header_kind>
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot reports zero parse diagnostics
    And standalone backplot confirms <header_kind> geometry and metadata

    Examples:
      | header_kind                 |
      | standalone-tool-spec-header |
      | fusion-stock-and-taper      |
      | b-axis-rotary-header        |
      | c-axis-rotary-header        |

  Scenario: Modal G4 dwell, G53 and G30 retracts, G55 through G59.3 work offsets, M4 spindle, and M7/M8/M9 coolant parse with expected diagnostics
    Given an external G-code program exercising extended-modal-codes
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot confirms extended-modal-codes geometry and metadata

  Scenario Outline: Opening external G-code with the <fault> modal feed or code fault reports a diagnostic on line <line>
    Given an external G-code file containing the <fault> modal fault on line <line>
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot reports a modal diagnostic for <fault> on line <line>

    Examples:
      | fault              | line |
      | g93-missing-f      | 6    |
      | g93-zero-f         | 6    |
      | negative-feedrate  | 5    |
      | stray-close-paren  | 4    |
      | unknown-m-code     | 4    |
      | unknown-word-char  | 4    |

  Scenario Outline: Opening external G-code exercising <program_kind> preserves headers, planes, and modal transitions
    Given an external G-code program exercising extended <program_kind> syntax
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot confirms extended <program_kind> syntax behavior

    Examples:
      | program_kind                  |
      | chipcutter-full-header        |
      | chipcutter-inch-box-header    |
      | xz-and-yz-plane-arcs          |
      | canned-cycle-motion-cancel    |
      | block-delete-and-line-numbers |

  Scenario Outline: Opening external G-code with the <fault> extended fault reports a <severity> diagnostic on line <line>
    Given an external G-code file containing the <fault> extended fault on line <line>
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot reports a <severity> extended diagnostic for <fault> on line <line>

    Examples:
      | fault                 | severity | line |
      | zero-r-radius         | error    | 6    |
      | short-r-clamp-warning | warning  | 6    |
      | fractional-p-turns    | error    | 6    |
      | excessive-p-turns     | error    | 6    |
      | invalid-gm-decimal    | warning  | 4    |
      | out-of-range-gm-code  | warning  | 4    |
