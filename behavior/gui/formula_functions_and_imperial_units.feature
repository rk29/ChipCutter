@gui @expressions
Feature: Mathematical Formula Functions and Imperial Display Unit Formatting
  As a CNC Machinist
  I want formula expression inputs to evaluate trigonometric, angle, and bounding math functions accurately, default bare inputs to inches in imperial projects, report clear math diagnostics on invalid formulas, and format machining readouts in imperial units
  So that I can enter shop-floor calculations in either metric or imperial units without manual conversions or silent errors

  @ignore
  Scenario: Evaluating trigonometric, angle conversion, square root, absolute value, and minimum or maximum formulas produces exact lengths
    Given a formula expression input configured with generated cutting tool and stock variables
    When I enter trig-and-angle-formulas into the input
    And I enter min-max-sqrt-abs-formulas into the input
    Then the mathematical formula functions evaluate to exact lengths

  @ignore
  Scenario: Evaluating bare numeric expressions under imperial project units converts lengths accurately to millimeters
    Given a formula expression input configured with imperial default units
    When I enter imperial-default-unit-formulas into the input
    Then the bare imperial expressions evaluate to exact millimeter lengths

  @ignore
  Scenario: Entering division by zero, unknown function, wrong argument count, or overly complex formulas reports specific math diagnostics safely
    Given a formula expression input configured with generated cutting tool and stock variables
    When I enter invalid-math-diagnostic-formulas into the input
    Then each invalid math formula reports its specific diagnostic without corrupting the stored value

  @ignore
  Scenario: Switching display units to imperial formats feedrate, surface speed, chipload, and area accurately
    Given a formula expression input configured with imperial default units
    When I format generated machining feedrate, surface speed, chipload, and area in imperial display units
    Then the imperial display formatters produce exact inch-per-minute, surface-feet-per-minute, inch-per-tooth, and square-inch readouts
