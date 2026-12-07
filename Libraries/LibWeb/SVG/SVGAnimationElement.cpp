/*
 * Copyright (c) 2025, Miguel Sacristán Izcue <miguel_tete17@hotmail.com>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibWeb/SVG/SVGAnimationElement.h>

#include <AK/Math.h>
#include <AK/NumericLimits.h>
#include <LibWeb/CSS/PropertyNameAndID.h>
#include <LibWeb/CSS/StyleEngineInput.h>
#include <LibWeb/CSS/StyleValues/StyleValue.h>
#include <LibWeb/DOM/Document.h>
#include <LibWeb/HTML/EventNames.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/HTML/Scripting/TemporaryExecutionContext.h>
#include <LibWeb/HTML/Window.h>
#include <LibWeb/HighResolutionTime/TimeOrigin.h>
#include <LibWeb/Layout/Node.h>
#include <LibWeb/SVG/AttributeNames.h>
#include <LibWeb/SVG/AttributeParsing.h>
#include <LibWeb/SVG/SMILTimeContainer.h>
#include <LibWeb/SVG/SVGSVGElement.h>
#include <LibWeb/SVG/SVGTextPathElement.h>
#include <LibWeb/SVG/TimeEvent.h>
#include <LibWeb/WebIDL/DOMException.h>

namespace Web::SVG {

SVGAnimationElement::SVGAnimationElement(DOM::RustMadePrefix prefix)
    : SVGElement(prefix)
{
}

void SVGAnimationElement::visit_edges(Cell::Visitor& visitor)
{
    Base::visit_edges(visitor);
    if (m_animation.has_value())
        m_animation->visit_edges(visitor);
    visitor.visit(m_animation_time_container);
}

void SVGAnimationElement::finalize()
{
    Base::finalize();
    if (auto animation = exchange(m_animation, {}); animation.has_value())
        Animations::RustFFI::animations_smil_animation_let_go(&animation->record());
}

void SVGAnimationElement::inserted()
{
    Base::inserted();
    update_animation();
}

void SVGAnimationElement::removed_from(IsSubtreeRoot is_subtree_root, Node* old_ancestor, Node& old_root)
{
    Base::removed_from(is_subtree_root, old_ancestor, old_root);
    update_animation();
}

void SVGAnimationElement::moved_from(IsSubtreeRoot is_subtree_root, GC::Ptr<Node> old_ancestor)
{
    Base::moved_from(is_subtree_root, old_ancestor);
    update_animation();
}

void SVGAnimationElement::attribute_changed(Utf16FlyString const& name, Optional<Utf16String> const& old_value, Optional<Utf16String> const& value, Optional<Utf16FlyString> const& namespace_)
{
    Base::attribute_changed(name, old_value, value, namespace_);
    if (first_is_one_of(name, AttributeNames::attributeName, AttributeNames::begin, AttributeNames::dur, AttributeNames::fill, AttributeNames::repeatCount, AttributeNames::repeatDur) && !namespace_.has_value())
        update_animation();
}

GC::Ptr<SMILTimeContainer> SVGAnimationElement::time_container()
{
    auto outermost_svg_element = this->outermost_svg_element();
    return outermost_svg_element ? outermost_svg_element->time_container() : nullptr;
}

// https://svgwg.org/specs/animations/#HrefAttribute
GC::Ptr<SVGElement> SVGAnimationElement::target_element()
{
    // FIXME: A URL reference to the element which is the target of this animation element and which therefore will be
    //        modified over time.
    // If the ‘href’ attribute or the deprecated ‘xlink:href’ attribute is not provided, then the target element will
    // be the immediate parent element of the current animation element.
    return as_if<SVGElement>(parent_element().ptr());
}

// https://svgwg.org/specs/animations/#AttributeNameAttribute
Optional<CSS::PropertyID> SVGAnimationElement::target_property() const
{
    auto attribute_name = get_attribute(AttributeNames::attributeName);
    if (!attribute_name.has_value())
        return {};

    // That is, when determining if ‘attributeName’ corresponds to an attribute name or a CSS property name, the
    // implementation must first search through the list of CSS properties for a matching property name.
    // NB: Neither custom properties nor properties that cannot be animated have an animation.
    auto property_id = CSS::property_id_from_string(*attribute_name);
    if (!property_id.has_value() || property_id == CSS::PropertyID::Custom || !CSS::is_animatable_property(*property_id))
        return {};

    return property_id;
}

// https://svgwg.org/specs/animations/#DurAttribute
double SVGAnimationElement::simple_duration() const
{
    // If the animation does not have a ‘dur’ attribute, the simple duration is indefinite.
    auto dur = get_attribute(AttributeNames::dur);
    if (!dur.has_value())
        return AK::Infinity<double>;

    // Clock-value
    //     Specifies the length of the simple duration in presentation time. Value must be greater than 0.
    if (auto duration = parse_clock_value_in_milliseconds(*dur); duration.has_value() && *duration > 0)
        return *duration;

    // NB: An "indefinite" value specifies an indefinite simple duration, SVG ignores a "media" value, and SMIL
    //     Animation ignores a value with any error in its syntax. Each leaves the simple duration indefinite.
    return AK::Infinity<double>;
}

// https://svgwg.org/specs/animations/#RepeatCountAttribute
Optional<double> SVGAnimationElement::repeat_count() const
{
    // Specifies the number of iterations of the animation function. It can have the following attribute values:
    auto repeat_count = get_attribute(AttributeNames::repeatCount);
    if (!repeat_count.has_value())
        return {};

    // <number>
    //     This is a (base 10) "floating point" numeric value that specifies the number of iterations. It can include
    //     partial iterations expressed as fraction values. A fractional value describes a portion of the simple
    //     duration. Values must be greater than 0.
    if (auto count = parse_number_percentage(*repeat_count); count.has_value() && !count->is_percentage()
        && count->value() > 0 && isfinite(count->value())) {
        return count->value();
    }

    // indefinite
    //     The animation is defined to repeat indefinitely (i.e. until the document ends).
    if (*repeat_count == "indefinite"sv)
        return AK::Infinity<double>;

    // NB: SMIL Animation ignores a value with any error in its syntax.
    return {};
}

// https://svgwg.org/specs/animations/#RepeatDurAttribute
Optional<double> SVGAnimationElement::repeat_duration() const
{
    auto value = get_attribute(AttributeNames::repeatDur);
    if (!value.has_value())
        return {};
    if (*value == "indefinite"sv)
        return AK::Infinity<double>;
    return parse_clock_value_in_milliseconds(*value);
}

// https://svgwg.org/specs/animations/#FillAttribute
Animations::RustFFI::FillMode SVGAnimationElement::fill_mode() const
{
    // freeze
    //     The animation effect F(t) is defined to freeze the effect value at the last value of the active duration.
    if (auto fill = get_attribute(AttributeNames::fill); fill.has_value() && *fill == "freeze"sv)
        return Animations::RustFFI::FillMode::Forwards;

    // remove
    //     The animation effect is removed (no longer applied) when the active duration of the animation is over.
    return Animations::RustFFI::FillMode::None;
}

// https://svgwg.org/specs/animations/#RestartAttribute
SVGAnimationElement::Restart SVGAnimationElement::restart() const
{
    // NB: SMIL Animation ignores a value with any error in its syntax, which leaves the default value of always.
    auto restart = get_attribute(AttributeNames::restart);
    if (restart == "whenNotActive"sv)
        return Restart::WhenNotActive;
    if (restart == "never"sv)
        return Restart::Never;
    return Restart::Always;
}

// https://svgwg.org/specs/animations/#BeginValueListSyntax
static Optional<double> parse_offset_value_in_milliseconds(Utf16View value)
{
    // offset-value ::= ( S? "+" | "-" S? )? ( Clock-value )
    auto sign = 1.;
    if (value.starts_with(u"+"sv) || value.starts_with(u"-"sv)) {
        if (value.starts_with(u"-"sv))
            sign = -1.;
        value = value.substring_view(1).trim_ascii_whitespace(TrimMode::Left);
    }
    auto clock_value = parse_clock_value_in_milliseconds(value);
    if (!clock_value.has_value())
        return {};
    return sign * *clock_value;
}

// https://svgwg.org/specs/animations/#BeginAttribute
Optional<double> SVGAnimationElement::begin_time_from_begin_attribute() const
{
    // NB: The initial value is 0s.
    auto begin = get_attribute(AttributeNames::begin);
    if (!begin.has_value())
        return 0;

    // The attribute value is a semicolon separated list of values.
    // The interpretation of a list of begin times is detailed in SMIL Animation's section on "Evaluation of begin and
    // end time lists".
    // offset-value
    //     For SVG, the implicit syncbase begin is defined to be relative to the document begin.
    // "indefinite"
    //     The begin of the animation will be determined by a "beginElement()" method call or a hyperlink targeted to
    //     the element.
    // NB: The current interval begins at the earliest of the offset values, and without any, it has no begin time.
    // FIXME: Begin a new interval at each of the later offset values.
    // FIXME: Support the syncbase, event, repeat, accessKey and wallclock-sync values.
    Optional<double> earliest_begin_time;
    begin->utf16_view().for_each_split_view(';', SplitBehavior::KeepEmpty, [&](Utf16View item) {
        auto begin_time = parse_offset_value_in_milliseconds(item.trim_ascii_whitespace());
        if (begin_time.has_value() && (!earliest_begin_time.has_value() || *begin_time < *earliest_begin_time))
            earliest_begin_time = begin_time;
        return IterationDecision::Continue;
    });
    return earliest_begin_time;
}

// https://www.w3.org/TR/smil-animation/#Timing-EvaluationOfBeginEndTimeLists
Optional<double> SVGAnimationElement::interval_begin_time() const
{
    // NB: An instance time that a DOM method created replaces the begin times of the begin attribute, as it was only
    //     kept if it begins the current interval.
    if (m_begin_instance_time_from_dom.has_value())
        return m_begin_instance_time_from_dom;
    return begin_time_from_begin_attribute();
}

// https://www.w3.org/TR/smil-animation/#Timing-EvaluationOfBeginEndTimeLists
Optional<double> SVGAnimationElement::interval_end_time() const
{
    // NB: An end time before the begin time of the interval does not end it.
    // FIXME: Support the end attribute.
    auto begin_time = interval_begin_time();
    if (!begin_time.has_value() || !m_end_instance_time_from_dom.has_value() || *m_end_instance_time_from_dom < *begin_time)
        return {};
    return m_end_instance_time_from_dom;
}

bool SVGAnimationElement::is_active_at(double time) const
{
    auto begin_time = interval_begin_time();
    if (!begin_time.has_value() || time < *begin_time)
        return false;
    auto repeat_duration = this->repeat_duration();
    auto count = repeat_count().value_or(repeat_duration.has_value() ? AK::Infinity<double> : 1);
    auto active_end = *begin_time + min(simple_duration() * count, repeat_duration.value_or(AK::Infinity<double>));
    if (auto end_time = interval_end_time(); end_time.has_value())
        active_end = min(active_end, *end_time);
    return time < active_end;
}

double SVGAnimationElement::current_presentation_time()
{
    // NB: Like SVGSVGElement.getCurrentTime(), the time is 0 until the timeline has begun.
    auto time_container = this->time_container();
    if (!time_container || !time_container->has_begun())
        return 0;
    return time_container->current_time_in_milliseconds();
}

SVGKeyframe SVGAnimationElement::keyframe(double offset, CSS::PropertyID property_id, CSS::StyleValue const& value)
{
    SVGKeyframe keyframe;
    keyframe.offset = offset;
    set_keyframe_property(keyframe, property_id, value);
    return keyframe;
}

void SVGAnimationElement::set_keyframe_property(SVGKeyframe& keyframe, CSS::PropertyID property_id, CSS::StyleValue const& value)
{
    keyframe.properties.set(CSS::PropertyNameAndID::from_id(property_id), CSS::RustStyleValueHandle::retained(value.rust_style_value_data()));
}

// The keyframe set of the keyframes, in their order.
static Animations::KeyframeSetHandle keyframe_set_of(Vector<SVGKeyframe> const& keyframes)
{
    Vector<Animations::RustFFI::FfiProcessedKeyframe> processed_keyframes;
    Vector<Animations::RustFFI::FfiProcessedKeyframeProperty> properties;
    processed_keyframes.ensure_capacity(keyframes.size());
    for (auto const& keyframe : keyframes) {
        Animations::RustFFI::FfiProcessedKeyframe processed_keyframe {};
        processed_keyframe.offset = keyframe.offset;
        processed_keyframe.composite = Animations::RustFFI::CompositeOperationOrAuto::Auto;
        if (keyframe.easing.has_value()) {
            processed_keyframe.has_easing = true;
            processed_keyframe.easing = keyframe.easing->descriptor();
        }
        processed_keyframe.first_property = static_cast<u32>(properties.size());
        for (auto const& [property, property_value] : keyframe.properties) {
            properties.append({
                .property_id = to_underlying(property.id()),
                .custom_name = property.is_custom_property() ? property.name().raw_identity() : 0,
                .value = property_value.data(),
            });
        }
        processed_keyframe.property_count = static_cast<u32>(properties.size()) - processed_keyframe.first_property;
        processed_keyframes.unchecked_append(processed_keyframe);
    }
    return Animations::KeyframeSetHandle::adopt(Animations::RustFFI::animations_keyframe_set_from_processed_keyframes(processed_keyframes.span(), properties.span()));
}

void SVGAnimationElement::update_animation()
{
    if (auto animation = exchange(m_animation, {}); animation.has_value()) {
        if (m_text_path_attribute_animation.has_value()) {
            m_text_path_attribute_animation.clear();
            if (auto effect = animation->effect(); effect.has_value()) {
                if (auto* target = as_if<SVGTextPathElement>(effect->target()))
                    target->refresh_animated_attributes();
            }
        }
        exchange(m_animation_time_container, nullptr)->remove_animation(*animation);
        // NB: Canceling an animation that is not idle runs in an execution context, as an Animation's does.
        Optional<HTML::TemporaryExecutionContext> execution_context;
        if (animation->play_state() != Animations::RustFFI::AnimationPlayState::Idle)
            execution_context.emplace(document().relevant_settings_object());
        Animations::RustFFI::animations_animation_cancel(&animation->record(), true, Animations::web_animation_perform_host_effect);
        execution_context.clear();
        Animations::RustFFI::animations_smil_animation_let_go(&animation->record());
    }

    if (!is_connected())
        return;
    auto time_container = this->time_container();
    if (!time_container)
        return;
    auto target = target_element();
    if (!target)
        return;
    auto property_id = target_property();
    Vector<SVGKeyframe> keyframes;
    Optional<SVGTextPathAttributeAnimation> attribute_animation;
    if (property_id.has_value()) {
        if (auto size_property = target->svg_viewport_size_property(CSS::string_from_property_id(*property_id)); size_property.has_value() && !CSS::svg_element_has_css_layout_box(*target))
            property_id = size_property;
        keyframes = this->keyframes(*target, *property_id);
        if (keyframes.is_empty())
            return;
    } else {
        attribute_animation = text_path_attribute_keyframes(*target);
        if (!attribute_animation.has_value())
            return;
    }
    auto begin_time = interval_begin_time();
    if (!begin_time.has_value())
        return;

    // NB: The animation's current time is kept equal to the time of the timeline of the SVG document fragment, so the
    //     interval begins after a delay of its begin time.
    // FIXME: Resolve the interval from the other timing attributes.
    // FIXME: A running animation requests a rendering update on every frame, even when its output cannot change, as
    //        with an indefinite one. This keeps the rendering loop running for as long as such an animation is active.
    auto duration = simple_duration();
    auto repeat_duration = this->repeat_duration();
    auto count = repeat_count().value_or(repeat_duration.has_value() ? AK::Infinity<double> : 1);
    auto duration_limit = repeat_duration.value_or(AK::Infinity<double>);
    if (auto end_time = interval_end_time(); end_time.has_value())
        duration_limit = min(duration_limit, *end_time - *begin_time);

    Animations::RustFFI::SpecifiedEffectTiming timing {
        .start_delay = *begin_time,
        .end_delay = 0,
        .iteration_duration = { .is_auto = false, .milliseconds = duration },
        .iteration_start = 0,
        .iteration_count = count,
        .fill_mode = static_cast<Animations::RustFFI::FillMode>(to_underlying(fill_mode())),
        .playback_direction = Animations::RustFFI::PlaybackDirection::Normal,
    };
    Optional<CSS::EasingFunction> timing_function;

    // https://www.w3.org/TR/smil-animation/#ComputingActiveDur
    if (isfinite(duration_limit)) {
        if (isinf(duration)) {
            // NB: With an indefinite simple duration, the animation holds its starting value.
            timing.iteration_duration.milliseconds = duration_limit;
            timing.iteration_count = 1;
            timing_function = CSS::EasingFunction::parse("linear(0, 0)"_utf16);
        } else {
            auto duration_limited_count = duration_limit / duration;
            auto nearest_integer = AK::round(duration_limited_count);
            // Equivalent clock values can round differently when converted to milliseconds.
            if (isfinite(duration_limited_count) && nearest_integer >= 1
                && AK::fabs(duration_limited_count - nearest_integer) <= nearest_integer * NumericLimits<double>::epsilon()) {
                duration_limited_count = nearest_integer;
            }
            timing.iteration_count = min(timing.iteration_count, duration_limited_count);
        }
    }

    auto keyframe_set = keyframe_set_of(keyframes);
    auto timing_function_descriptor = timing_function.has_value() ? timing_function->descriptor() : CSS::EasingFunction::Descriptor {};
    Utf16FlyString timing_function_serialization = timing_function.has_value() ? Utf16FlyString { timing_function->to_utf16_string() } : Utf16FlyString {};
    Animations::RustFFI::FfiSmilAnimation description {
        .animation_element = this,
        .target = target.ptr(),
        .keyframes = keyframe_set.ptr(),
        .timing = timing,
        .timing_function = timing_function.has_value() ? &timing_function_descriptor : nullptr,
        .timing_function_serialization = timing_function_serialization.raw_identity(),
        .begin_time = *begin_time,
        .accumulates_motion_path_translation = accumulates_motion_path_translation(),
    };
    m_animation = Animations::AnimationRef::adopt(*Animations::RustFFI::animations_smil_animation_create(&description, Animations::web_animation_perform_host_effect));
    if (attribute_animation.has_value())
        m_text_path_attribute_animation = attribute_animation.release_value();
    else
        CSS::record_attr_names_read_by_keyframes(*target, keyframe_set);
    m_animation_time_container = time_container;
    time_container->add_animation(*m_animation);
    if (auto* text_path = text_path_attribute_target(); text_path && time_container->has_begun())
        text_path->refresh_animated_attributes();

    // NB: Time events are raised for intervals that begin from now on.
    if (!m_time_events_last_checked_time.has_value())
        m_time_events_last_checked_time = current_presentation_time();
}

SVGTextPathElement* SVGAnimationElement::text_path_attribute_target() const
{
    if (!m_text_path_attribute_animation.has_value())
        return nullptr;
    if (auto effect = m_animation->effect(); effect.has_value())
        return as_if<SVGTextPathElement>(effect->target());
    return nullptr;
}

Optional<SVGTextPathAttributeValue> SVGAnimationElement::sample_text_path_attribute(SVGTextPathElement const& target, Optional<SVGTextPathAttributeValue> const& underlying) const
{
    if (!m_text_path_attribute_animation.has_value() || !m_animation_time_container->has_begun())
        return {};
    auto const& animation = *m_text_path_attribute_animation;
    auto progress = Animations::RustFFI::animations_smil_attribute_progress(&m_animation->record(), m_animation_time_container->current_time_in_milliseconds());
    if (!progress.has_value)
        return {};

    auto const& frames = animation.keyframes;
    size_t index = 0;
    while (index + 1 < frames.size() && frames[index + 1].offset <= progress.value)
        ++index;

    auto const& from = frames[index];
    Optional<SVGTextPathAttributeValue> base;
    auto const* from_value = from.value.ptr();
    if (!from_value)
        from_value = underlying.ptr();
    if (!from_value) {
        if (animation.name == AttributeNames::path)
            base = SVGTextPathAttributeValue { parse_path_data(target.get_attribute_value(AttributeNames::path)) };
        else
            base = SVGTextPathAttributeValue { target.base_start_offset().value_or(SVGLengthValue::number(0)) };
        from_value = base.ptr();
    }
    auto select_from = [&]() -> Optional<SVGTextPathAttributeValue> {
        if (from_value == underlying.ptr())
            return {};
        if (base.has_value())
            return base.release_value();
        return *from_value;
    };
    if (index + 1 == frames.size() || progress.value == from.offset)
        return select_from();

    auto const& to = frames[index + 1];
    auto fraction = (progress.value - from.offset) / (to.offset - from.offset);
    if (from.easing.has_value()) {
        auto easing = from.easing->descriptor();
        fraction = Animations::RustFFI::animations_smil_attribute_ease(&easing, fraction);
    }
    auto const& to_value = *to.value;
    if (fraction == 0)
        return select_from();
    if (fraction == 1)
        return to_value;
    if (animation.name == AttributeNames::path) {
        if (auto path = from_value->get<Path>().interpolate(to_value.get<Path>(), static_cast<float>(fraction)); path.has_value())
            return SVGTextPathAttributeValue { path.release_value() };
    } else {
        auto from_offset = from_value->get<SVGLengthValue>();
        auto to_offset = to_value.get<SVGLengthValue>();
        auto interpolate = [fraction](double start, double end) { return start + (end - start) * fraction; };
        if (from_offset.kind() == SVGLengthValue::Kind::Length && to_offset.kind() == SVGLengthValue::Kind::Length && from_offset.unit() == to_offset.unit())
            return SVGTextPathAttributeValue { SVGLengthValue::length(interpolate(from_offset.value(), to_offset.value()), from_offset.unit()) };
        if (from_offset.kind() == SVGLengthValue::Kind::Percentage && to_offset.kind() == SVGLengthValue::Kind::Percentage)
            return SVGTextPathAttributeValue { SVGLengthValue::percentage(interpolate(from_offset.value(), to_offset.value())) };
        auto absolute_value = [](SVGLengthValue offset) -> Optional<double> {
            if (offset.kind() == SVGLengthValue::Kind::Number)
                return offset.value();
            if (offset.kind() == SVGLengthValue::Kind::Length && offset.to_length().is_absolute())
                return offset.to_length().absolute_length_to_px_without_rounding();
            return {};
        };
        auto from_absolute = absolute_value(from_offset);
        auto to_absolute = absolute_value(to_offset);
        if (from_absolute.has_value() && to_absolute.has_value())
            return SVGTextPathAttributeValue { SVGLengthValue::number(interpolate(*from_absolute, *to_absolute)) };
    }
    if (fraction < 0.5)
        return select_from();
    return to_value;
}

// https://svgwg.org/specs/animations/#__svg__SVGAnimationElement__onbegin
void SVGAnimationElement::set_onbegin(GC::Ptr<WebIDL::CallbackType> value)
{
    set_event_handler_attribute(HTML::EventNames::beginEvent, value);
}

// https://svgwg.org/specs/animations/#__svg__SVGAnimationElement__onbegin
GC::Ptr<WebIDL::CallbackType> SVGAnimationElement::onbegin()
{
    return event_handler_attribute(HTML::EventNames::beginEvent);
}

// https://svgwg.org/specs/animations/#__svg__SVGAnimationElement__onend
void SVGAnimationElement::set_onend(GC::Ptr<WebIDL::CallbackType> value)
{
    set_event_handler_attribute(HTML::EventNames::endEvent, value);
}

// https://svgwg.org/specs/animations/#__svg__SVGAnimationElement__onend
GC::Ptr<WebIDL::CallbackType> SVGAnimationElement::onend()
{
    return event_handler_attribute(HTML::EventNames::endEvent);
}

// https://svgwg.org/specs/animations/#__svg__SVGAnimationElement__onrepeat
void SVGAnimationElement::set_onrepeat(GC::Ptr<WebIDL::CallbackType> value)
{
    set_event_handler_attribute(HTML::EventNames::repeatEvent, value);
}

// https://svgwg.org/specs/animations/#__svg__SVGAnimationElement__onrepeat
GC::Ptr<WebIDL::CallbackType> SVGAnimationElement::onrepeat()
{
    return event_handler_attribute(HTML::EventNames::repeatEvent);
}

// https://svgwg.org/specs/animations/#__svg__SVGAnimationElement__getStartTime
WebIDL::ExceptionOr<float> SVGAnimationElement::get_start_time()
{
    // Returns the begin time, in seconds, for this animation element's current interval, if it exists, regardless of
    // whether the interval has begun yet. If there is no current interval, then a DOMException with code
    // INVALID_STATE_ERR is thrown.
    auto begin_time = is_connected() && time_container() ? interval_begin_time() : Optional<double> {};
    if (!begin_time.has_value())
        return WebIDL::InvalidStateError::create(HTML::relevant_realm(*this), "The animation element has no current interval"_utf16);
    return static_cast<float>(*begin_time / 1000.);
}

// https://svgwg.org/specs/animations/#__svg__SVGAnimationElement__getCurrentTime
float SVGAnimationElement::get_current_time()
{
    // Returns the current time in seconds relative to time zero for the given time container.
    // NB: Like SVGSVGElement.getCurrentTime(), return 0 until the timeline has begun, and for an animation element
    //     outside of an SVG document fragment.
    auto time_container = is_connected() ? this->time_container() : nullptr;
    if (!time_container || !time_container->has_begun())
        return 0;
    return static_cast<float>(time_container->current_time_in_milliseconds() / 1000.);
}

// https://svgwg.org/specs/animations/#__svg__SVGAnimationElement__getSimpleDuration
WebIDL::ExceptionOr<float> SVGAnimationElement::get_simple_duration()
{
    // Returns the number of seconds for the simple duration for this animation. If the simple duration is undefined
    // (e.g., the end time is indefinite), then an exception is raised.
    // NB: The exception is a DOMException with code NOT_SUPPORTED_ERR.
    auto duration = simple_duration();
    if (isinf(duration))
        return WebIDL::NotSupportedError::create(HTML::relevant_realm(*this), "The simple duration is indefinite"_utf16);
    return static_cast<float>(duration / 1000.);
}

// https://svgwg.org/specs/animations/#__svg__SVGAnimationElement__beginElement
void SVGAnimationElement::begin_element()
{
    // Creates a begin instance time for the current time. The new instance time is added to the begin instance times
    // list. The behavior of this method is equivalent to beginElementAt(0).
    begin_element_at(0);
}

// https://svgwg.org/specs/animations/#__svg__SVGAnimationElement__beginElementAt
void SVGAnimationElement::begin_element_at(float offset)
{
    // NB: An animation element outside of an SVG document fragment has no timeline to create an instance time on.
    if (!is_connected() || !time_container())
        return;

    // Creates a begin instance time for the current time plus the specified offset. The new instance time is added to
    // the begin instance times list.
    // The instance time associated with a beginElementAt() or endElementAt() call is the current presentation time at
    // the time of the DOM method call, plus or minus the specified offset.
    auto current_time = current_presentation_time();
    auto instance_time = current_time + static_cast<double>(offset) * 1000.;

    // Note that beginElement() is subject to the ‘restart’ attribute in the same manner that event-based begin timing
    // is.
    switch (restart()) {
    case Restart::Always:
        // The animation can be restarted at any time.
        break;
    case Restart::WhenNotActive:
        // The animation can only be restarted when it is not active (i.e. after the active end). Attempts to restart
        // the animation during its active duration are ignored.
        if (is_active_at(current_time))
            return;
        break;
    case Restart::Never:
        // The element cannot be restarted for the remainder of the current simple duration of the parent time
        // container.
        if (auto begin_time = interval_begin_time(); begin_time.has_value() && *begin_time <= current_time)
            return;
        break;
    }

    // NB: An instance time that is still to come does not replace the begin of a current interval that begins
    //     before it, and that has not ended.
    // FIXME: Begin a new interval at such an instance time once it is reached.
    if (instance_time > current_time) {
        if (auto begin_time = interval_begin_time(); begin_time.has_value() && *begin_time <= instance_time
            && (current_time < *begin_time || is_active_at(current_time))) {
            return;
        }
    }

    // NB: The new interval ends only at an end instance time after its begin, so that one created at the same time
    //     by an earlier endElement() call does not end it at once.
    m_begin_instance_time_from_dom = instance_time;
    if (m_end_instance_time_from_dom.has_value() && *m_end_instance_time_from_dom <= instance_time)
        m_end_instance_time_from_dom.clear();
    update_animation();
}

// https://svgwg.org/specs/animations/#__svg__SVGAnimationElement__endElement
void SVGAnimationElement::end_element()
{
    // Creates an end instance time for the current time. The new instance time is added to the end instance times
    // list. The behavior of this method is equivalent to endElementAt(0).
    end_element_at(0);
}

// https://svgwg.org/specs/animations/#__svg__SVGAnimationElement__endElementAt
void SVGAnimationElement::end_element_at(float offset)
{
    // NB: An animation element outside of an SVG document fragment has no timeline to create an instance time on.
    if (!is_connected() || !time_container())
        return;

    // Creates a end instance time for the current time plus the specified offset. The new instance time is added to
    // the end instance times list.
    // The instance time associated with a beginElementAt() or endElementAt() call is the current presentation time at
    // the time of the DOM method call, plus or minus the specified offset.
    m_end_instance_time_from_dom = current_presentation_time() + static_cast<double>(offset) * 1000.;
    update_animation();
}

void SVGAnimationElement::queue_time_event(Animations::RustFFI::TimeEventType type, i32 detail)
{
    // NB: Time events are dispatched along with the other animation events of the document, which creates each as it
    //     dispatches it, with the time stamp of now, and schedules each at the time of the animation's timeline.
    document().append_pending_animation_event(*m_animation, {
                                                                .kind = Animations::RustFFI::PendingAnimationEventKind::Time,
                                                                .css_event_type = {},
                                                                .playback_event_type = {},
                                                                .time_event_type = type,
                                                                .detail = detail,
                                                                .elapsed_time = 0,
                                                                .current_time = {},
                                                                .timeline_time = {},
                                                                .scheduled_event_time = {},
                                                                .time_stamp = HighResolutionTime::current_high_resolution_time(HTML::relevant_global_object(*this)),
                                                            });
}

void SVGAnimationElement::dispatch_pending_time_event(Animations::RustFFI::FfiPendingAnimationEvent const& pending_event)
{
    auto const& type = [&] -> Utf16FlyString const& {
        switch (pending_event.time_event_type) {
        case Animations::RustFFI::TimeEventType::Begin:
            return HTML::EventNames::beginEvent;
        case Animations::RustFFI::TimeEventType::End:
            return HTML::EventNames::endEvent;
        case Animations::RustFFI::TimeEventType::Repeat:
            return HTML::EventNames::repeatEvent;
        }
        VERIFY_NOT_REACHED();
    }();
    auto& document = this->document();
    auto event = create_time_event(HTML::relevant_realm(*this), type, document.window() ? document.window()->window().ptr() : nullptr, pending_event.detail, pending_event.time_stamp);
    dispatch_event(event);
}

// https://svgwg.org/specs/animations/#InterfaceTimeEvent
void SVGAnimationElement::queue_time_events_if_necessary()
{
    // FIXME: Raise time events for an animation element without a target or animated property too.
    auto time_container = is_connected() ? this->time_container() : nullptr;
    if (!m_animation.has_value() || !time_container || !time_container->has_begun())
        return;

    auto current_time = time_container->current_time_in_milliseconds();
    auto last_checked_time = exchange(m_time_events_last_checked_time, current_time);
    auto begin_time = interval_begin_time();
    auto is_active = is_active_at(current_time);

    // endEvent
    //     This event is raised at the active end of the element. Note that this event is not raised at the simple end
    //     of each repeat.
    //     Note that if an element is restarted while it is currently playing, the element will raise an end event and
    //     another begin event, as the element restarts.
    if (m_time_events_reported_active && (!is_active || begin_time != m_time_events_begin_time)) {
        m_time_events_reported_active = false;
        queue_time_event(Animations::RustFFI::TimeEventType::End);
    }

    // beginEvent
    //     This event is raised when the element local timeline begins to play. It will be raised each time the element
    //     begins the active duration (i.e. when it restarts, but not when it repeats).
    if (is_active && !m_time_events_reported_active) {
        m_time_events_reported_active = true;
        m_time_events_begin_time = begin_time;
        m_time_events_iteration = isinf(simple_duration()) ? 0 : floor((current_time - *begin_time) / simple_duration());
        queue_time_event(Animations::RustFFI::TimeEventType::Begin);
        return;
    }

    // NB: An interval that began and ended since the time events were last checked raises both events.
    if (!is_active && begin_time.has_value() && begin_time != m_time_events_begin_time && last_checked_time.has_value()
        && *begin_time >= *last_checked_time && *begin_time <= current_time) {
        m_time_events_begin_time = begin_time;
        queue_time_event(Animations::RustFFI::TimeEventType::Begin);
        queue_time_event(Animations::RustFFI::TimeEventType::End);
        return;
    }

    // repeatEvent
    //     This event is raised when an element local timeline repeats. It will be raised each time the element
    //     repeats, after the first iteration. The event provides a numerical indication of which repeat iteration is
    //     beginning. The value is a 0-based integer, but the repeat event is not raised for the first iteration and
    //     so the observed values of the detail attribute will be >= 1.
    if (is_active && !isinf(simple_duration())) {
        auto iteration = floor((current_time - *begin_time) / simple_duration());
        auto previous_iteration = exchange(m_time_events_iteration, iteration);
        if (iteration > previous_iteration)
            queue_time_event(Animations::RustFFI::TimeEventType::Repeat, static_cast<i32>(min(iteration, static_cast<double>(NumericLimits<i32>::max()))));
    }
}

}
